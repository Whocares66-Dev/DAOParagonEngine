//! A creature's melee ring, as DAOLib's lib-agent-2 read it (dev notes `ring-places` and
//! `ring-centre`, 2026-10-18; `dao/Addresses.h`, "A creature's melee rings kept up to date";
//! `dao/Attack.cpp`, `Rings`): the places round a target that its melee attackers stand on. Every
//! creature has a ring; the attacker asks the target for its place (`MeleeRingSpot`, slot 38,
//! `0x006A8EE0`, then `0x007CC5B0` and the ring's claim `0x007CC2B0`) on every update of its
//! approach, claiming it, and walks to it.
//!
//! Read: a ring has 40 places of 9 degrees (`0x007CB400`), place i from 9i degrees clockwise from
//! +Y, fixed to the world; its radius is the creature's `PerSpace` + 1.2 + 0.1; its centre is the
//! creature's position plus its ring offset (`MeleeRingOffset` clamped to +-0.5, times 0.6, `0x006AC2A0`)
//! along its facing (`0x006A3060`); a
//! claim releases the attacker's places, tries the place under the attacker's bearing from the
//! centre and then the ones either side of it alternately (-1, +1, -2, +2, ...), takes a run of
//! 1 + 2m free places (m from the attacker's width), a point at the radius `(R - 0.1)` + the
//! attacker's `PerSpace` + its own ring offset on the ray through the place's middle, writes
//! the attacker over the run and a margin of two places each side. The places the ring's disabled
//! arc (`MeleeRingDisabledStart` and `End`, degrees from the facing) covers are not free.
//!
//! Rings 1 to 9 (`0x006AC2A0`, DAOLib dev/TURN_BASED.md, "Rings 1-9's anchor"): for N = 1..9 the
//! tables 124 + N (`meleering1` to `9`) by the appearance row: a table the install lacks is skipped, a
//! missing row (no `CrustID`) ends the loop, and a column a row lacks keeps the ring before's value. A ring's radius is its `Radius` + 1.2 + 0.1, its centre the
//! position of the creature's first crust node of that id (an MMH `crst` node's `MMHNodeCrustHookID`, 40
//! to 43 for the dragons), animated, as the host last placed it (`CreatureData::crust_nodes`; the
//! creature's position where it has none, or the id is 0), with an offset of 0. The arc: a bearing runs
//! from +Y clockwise, as the place indices do; it closes ceil(span / 9) places from
//! floor(wrap360(Start + F) / 9), F the facing's bearing and span = End - Start (+ 360 if negative)
//! (`0x007CB240`); a ring whose span is 360 or more is false at once (`0x007CC2B0`) and the choice
//! (`0x007CC5B0`, every ring by distance less radius) goes on to the next, so with none left the
//! approach is -5, with no fallback.
//!
//! The facing vector is the creature's orientation vector (+0x130, `SignedAngleBetween` 0x004D4D10 against +Y gives the bearing
//! the arc is marked from, `ring_facing`), read as it is: not the yaw for a tilted, short or zero vector. The near-only places (+9, `RefreshMeleeRing`
//! `0x006AC510`): read 2026-10-24 (DAOLib dev note `pa2-melee-ring-master.md`); the walls and the slope over
//! 60 degrees are kept ([`RingWalls`], `mark_near`). The stand point's inward retry is read (`MeleeRing::StandPoint`
//! `0x007CBA90`, DAOLib dev/TURN_BASED.md, "Melee ring: bodies, the stand point's retry"): the step is
//! max(0.1 * (den - dist), 0.01), a floor, and it gives up when r <= dist. A place is released only through a command's end
//! (`0x007CC060` has two callers, `0x006A3610` the command end and `0x007CC5E5` the choice's own release):
//! a dead target is not one, its attackers' commands end through the swing's -7 and that end releases.
//! The places' layout is DAOLib dev/TURN_BASED.md:201-247.
//!
//! The bodies (`refresh_bodies`; RefreshMeleeRing, ID 14701, and `MeleeRing::MarkPerceivedBody` `0x007CC870`,
//! DAOLib dev/TURN_BASED.md, "Melee ring: bodies"): every frame a ring that has a claimant records the creatures its owner
//! perceives as standing on the places their bodies cover, the nearer to the centre keeping a place, and any claim and
//! margin on a place so covered is gone. Read: inside the ring's stored radius (+0x10) a body is placed ON the radius; it
//! counts when that point is, in 2D, within the radius plus its own PersonalSpace of the centre, the bound included (`0x004EB340`);
//! `MeleeRing::PlacesCoveredBy` (`0x007CC730`) takes the place under its bearing and walks up and down from it, each way
//! stopping on a near-only place or at `0x007CB700` (true) or `0x007CB790` (false), then the id goes to the
//! guard slot (+0x14) of two places beyond each end (`0x007CB920`); `MeleeRing::ClearBody` (`0x007CBBF0`) first clears the body's
//! old marks and `0x007CB200` the guard marks (+0x14) of that id. Read: `0x007CB700` (the place's middle direction against the
//! direction to the point: stop when the dot product is negative), `0x007CB790` (the body's circle meets one of the place's
//! triangle's three edges, or the point is in the triangle), and the guard marks, symmetric about the bearing place by the run's
//! count (`MarkMargin` 0x007CB920, `body_places` and `refresh_bodies`). The marks are kept from one refresh to the next: each
//! refresh clears and marks again only the creatures the owner perceives, in ascending id, and a body the owner no longer
//! perceives keeps its places until `UpdatePerception` (0x006B89B0) loses it and takes it off every ring (`MeleeRings::ClearBody`
//! 0x007CBC50, [`clear_body`]); a ring with no claimant is emptied, bodies and all (`MeleeRing::Clear` 0x007CBDD0), unless
//! UpdateAlways. The claimants are a list of their own (`+0x30`), so a claimant whose places a body has taken is still
//! the ring's.
//!
//! `Stall` is the approach's standing rule (`0x007A9130`, DAOLib dev/TURN_BASED.md, "What ends an
//! approach otherwise").

use crate::math::{Quat, Vec2, Vec3};
use crate::world::objects::shapes::touches_edge;
use std::collections::HashMap;

use crate::game::combat::attack::reach::MELEE_REACH;
use crate::game::combat::attack::reach::per_space;
use crate::game::combat::hostile_to;
use crate::game::commands::{ATTACK, USE_ABILITY};
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// `WithinBand` (`0x007A3090`, DAOLib dev/TURN_BASED.md, "Why an attacker with a ring offset is never in
/// reach at its place"): the flat distance between `a` and `b` (z ignored) lies from `least` less 0.05 (not
/// below 0) to `most` plus 0.05 (the double at `0x00AF70B0`).
///
/// The exe's arithmetic: the squared distance is summed on the x87 and stored as a float, its root stored as a float; both
/// bounds are taken against the double slack and compared unrounded, so they are kept in `f64` here (0.05 as a float is a
/// hair above the double, and a distance of exactly that float is out of a band of most 0). A NaN `least` is kept, not
/// clamped (the clamp is taken only where 0 is above it), so nothing is within it.
pub fn within_band(a: Vec2, b: Vec2, most: f32, least: f32) -> bool {
    /// The band's slack, the double at `0x00AF70B0`.
    const SLACK: f64 = 0.05;
    let (dx, dy) = (f64::from(b.x - a.x), f64::from(b.y - a.y));
    let squared = (dx * dx + dy * dy) as f32;
    let d = f64::from(f64::from(squared).sqrt() as f32);
    let low = f64::from(least) - SLACK;
    let low = if low < 0.0 { 0.0 } else { low };
    d <= f64::from(most) + SLACK && low <= d
}

/// Whether a melee approach's walk has arrived: the move update (`0x007A9130`) answers 1 by `WithinBand` of
/// the goal, the ring place, with the sub-action's float 2, never set by AttackStep so 0, as `most`.
pub fn on_place(here: Vec2, place: Vec2) -> bool {
    within_band(here, place, 0.0, 0.0)
}

use crate::TABLE_APPEARANCE;
/// `meleering1` to `meleering9` are tables 125 to 133 (the dword table at `0x00B230FC`).
const TABLE_MELEERING: i32 = 124;
const MOST_RINGS: i32 = 9;
/// The places of a ring and the degrees of each (the table at `0x00B230F8`).
const PLACES: usize = 40;
const STEP: f32 = 9.0;
/// The places a run has before any other is covered: place 0's own (`WidthInPlaces`' `uVar5 = 1`, 0x007CB9E0).
const RUN_CENTRE: i32 = 1;
/// The places each covered place adds to a run, one to each side (`uVar5 + 2`, 0x007CB9E0's loop).
const RUN_PER_COVERED: i32 = 2;
/// What `MeleeRing::BuildPlaces` (0x007CB400) adds to the clamped radius (0x007CB41B `FADD double [0x00AE7D70]`): the double
/// 0.10000000149011612, the float 0.1 widened, so the sum stored as a float (0x007CB424) is the float sum.
const RADIUS_PAD: f32 = 0.1;
/// What the ring's radius adds to the personal space (1.2 and the [`RADIUS_PAD`] `0x007CB400` adds), for the tests' sums:
/// [`ring_radius`] adds the two apart, the clamp between them.
#[cfg(test)]
const RING_EXTRA: f32 = MELEE_REACH + RADIUS_PAD;
/// The bound `MeleeRingOffset` is clamped to, either way (`s_meleeRingOffsetLimit`, the float at `0x00C02204`;
/// `CreateMeleeRings` 0x006AC346..0x006AC393).
const MOST_OFFSET: f32 = 0.5;
/// The share of the clamped `MeleeRingOffset` ring 0 keeps as its offset (+0x24): the double at `0x00B0F500`, multiplied at
/// 0x006AC39E by `CreateMeleeRings` (the same double `SetupMovementPath` scales the personal space by,
/// [`crate::ai::movement::path_search::RADIUS_FACTOR`]).
pub(crate) const OFFSET_SHARE: f32 = 0.6;
/// Places each side of a claimed run that are marked as its margin: `MarkMargin` (0x007CB920) takes the larger of two statics,
/// both 1 (0x00C111D0, 0x00C111CC), and its loops run to it inclusive, so two places outward from each end.
const MARGIN: i32 = 2;

/// The least a ring's radius is before the 0.1 `BuildPlaces` adds (`MeleeRing::ClampRadius` 0x007CACE0, the float 1e-6 at 0x00B23120): a
/// guard the table's rows never reach (`MeleeRing::ValidateCountIndex` 0x007CAD00 leaves the places' count index at 0, the 40 of 0x00B230F8,
/// whatever it held).
const MIN_RADIUS: f32 = 1e-6;
/// The squared distance from a ring's centre at or below which `MarkPerceivedBody` leaves a body's point where it is (the
/// float at 0x00B23120, compared at 0x007CC95E; [`Ring::mark_perceived_body`]).
const NEAR_CENTRE: f32 = 1e-6;

/// `MeleeRing::ClampRadius` (0x007CACE0): a radius below [`MIN_RADIUS`] is raised to it; one at or above it, or NaN (the
/// x87 compare's unordered result skips the store), is kept as it is.
pub fn clamp_radius(radius: f32) -> f32 {
    if radius < MIN_RADIUS { MIN_RADIUS } else { radius }
}

/// A ring's stored radius from its space: clamped (`ClampRadius`), then [`RADIUS_PAD`] added (`BuildPlaces` 0x007CB400,
/// 0x007CB40E..0x007CB424).
pub fn ring_radius(space: f32) -> f32 {
    clamp_radius(space + MELEE_REACH) + RADIUS_PAD
}

/// A place's body distance when none stands on it: the float 65505.0 at 0x00B07ECC that `MeleeRing::BuildPlaces` (0x007CB400)
/// starts every place with (+0x10, 0x007CB572 and 0x007CB5CA).
const NO_BODY: f32 = 65505.0;

/// One ring's places: who claims each (+0x18), who has it as a margin (+0x1C), the perceived body's guard marks (+0x14),
/// the perceived body standing on it (+0xC, its distance +0x10) and whether a wall cuts it off (near-only, +9); and the
/// claimants, each with the first place of its claim (the list at +0x30).
#[derive(Clone, Debug)]
struct Ring {
    near: [bool; PLACES],
    claim: [u32; PLACES],
    margin: [u32; PLACES],
    guard: [u32; PLACES],
    body: [u32; PLACES],
    body_distance: [f32; PLACES],
    claimants: Vec<(u32, usize)>,
    /// The ring's `MeleeRingUpdateAlways` (+0x28), as the last refresh saw it: such a ring is not emptied for want of a claimant.
    always: bool,
}

impl Default for Ring {
    fn default() -> Self {
        Self {
            near: [false; PLACES],
            claim: [OBJECT_INVALID; PLACES],
            margin: [OBJECT_INVALID; PLACES],
            guard: [OBJECT_INVALID; PLACES],
            body: [OBJECT_INVALID; PLACES],
            body_distance: [NO_BODY; PLACES],
            claimants: Vec::new(),
            always: false,
        }
    }
}

impl Ring {
    /// No claimant: the exe empties such a ring (bodies and all) unless it is UpdateAlways.
    fn empty(&self) -> bool {
        self.claimants.is_empty()
    }

    /// `MeleeRing::ReleaseClaim` `0x007CC000`: every place the attacker claims and its margin (`MeleeRing::ClearClaimMargin` 0x007CB1C0, the places whose +0x1C is the id) go free.
    fn release_claim(&mut self, attacker: u32) {
        for h in self.claim.iter_mut().chain(self.margin.iter_mut()) {
            if *h == attacker {
                *h = OBJECT_INVALID;
            }
        }
        self.claimants.retain(|(h, _)| *h != attacker);
    }

    /// `MeleeRing::MarkClaimMargin` (0x007CB870): `id` as the margin (+0x1C) of `MARGIN` places from `from` downward, then of
    /// `MARGIN` from `to` upward (each loop 0 to `s_claimMarginPlaces`, 1 at 0x00C111CC, inclusive), each index through
    /// `WrapPlaceIndex` (0x007CAFF0), written only where the margin is free (-1, 0x007CB89C and 0x007CB8EF).
    fn mark_claim_margin(&mut self, from: i32, to: i32, id: u32) {
        let places = (0..MARGIN).map(|k| from - k).chain((0..MARGIN).map(|k| to + k));
        for p in places {
            let p = wrap_place_index(p) as usize;
            if self.margin[p] == OBJECT_INVALID {
                self.margin[p] = id;
            }
        }
    }

    /// Place `p` as [`place_free`] reads it: disabled from [`disabled_places`], its near-only mark and its four holders.
    fn place_free(&self, p: usize, disabled: &[bool; PLACES], attacker: u32, near_ok: bool) -> bool {
        let holders = [self.body[p], self.guard[p], self.margin[p], self.claim[p]];
        place_free(disabled[p], self.near[p], holders, attacker, near_ok)
    }

    /// A perceived body on place `p` at `distance` from the centre (`MarkPerceivedBody` 0x007CC870): it takes a place no body
    /// stands on whatever its distance (0x007CCA61 `CMP [ECX+0xC], -1`), or one whose body is farther (0x007CCA66..0x007CCA70:
    /// strictly, so the body marked first keeps a tie; a distance not a number takes no held place), and any claim, margin and
    /// guard mark there is gone either way (0x007CCA80..0x007CCA86).
    fn mark_body(&mut self, p: usize, who: u32, distance: f32) {
        if self.body[p] == OBJECT_INVALID || distance < self.body_distance[p] {
            self.body[p] = who;
            self.body_distance[p] = distance;
        }
        self.claim[p] = OBJECT_INVALID;
        self.margin[p] = OBJECT_INVALID;
        self.guard[p] = OBJECT_INVALID;
    }

    /// `MeleeRing::ClearBody` (0x007CBBF0): only `who`'s marks go, each place it stood on back to no body (0x007CBC19:
    /// distance 65505.0, body -1), then its guard marks (`ClearBodyMargin` 0x007CB200); every other body's stay.
    fn clear_body(&mut self, who: u32) {
        for p in 0..PLACES {
            if self.body[p] == who {
                self.body[p] = OBJECT_INVALID;
                self.body_distance[p] = NO_BODY;
            }
            if self.guard[p] == who {
                self.guard[p] = OBJECT_INVALID;
            }
        }
    }

    /// `MeleeRing::Clear` (0x007CBDD0) as a ring with no claimant gets it: every place back as `BuildPlaces` made it, its
    /// near-only mark (+9, 0x007CBE2E), body (+0xC, distance +0x10, 0x007CBE45..0x007CBE4B), guard (+0x14), claim (+0x18) and
    /// margin (+0x1C) marks (0x007CBE61..0x007CBE92) gone. Its disabled byte (+8, 0x007CBE17) is not kept here:
    /// [`disabled_places`] builds it afresh each time it is read.
    fn clear(&mut self) {
        self.near = [false; PLACES];
        self.body = [OBJECT_INVALID; PLACES];
        self.body_distance = [NO_BODY; PLACES];
        self.guard = [OBJECT_INVALID; PLACES];
        self.claim = [OBJECT_INVALID; PLACES];
        self.margin = [OBJECT_INVALID; PLACES];
    }

    /// `MeleeRing::MarkPerceivedBody` (0x007CC870) of one perceived creature at `at`, `space` its PersonalSpace: its old marks
    /// taken off first (`ClearBody`, 0x007CC8A5); its point at the ring's height (`PointAtRingHeight` 0x007CAF30) and its
    /// distance from the centre; inside the stored radius and more than a millimetre from the centre the point is put on the
    /// radius; then the places [`body_places`] lists for that point (none: nothing more, 0x007CCA1F) each take it where no
    /// body stands or it is nearer the centre than the body there ([`Ring::mark_body`]), every listed place losing its claim,
    /// margin and guard marks, and its guard marks (`MarkMargin` 0x007CB920) on the free places beyond a span of the list's
    /// count n, symmetric about the place of the point as it stood (not put on the radius), h = (n - 1) >> 1: from p - h - 1
    /// and p + h + 1, `MARGIN` places outward each.
    fn mark_perceived_body(&mut self, g: &Geom, who: u32, at: Vec3, space: f32) {
        self.clear_body(who);
        let centre = g.centre.xy();
        let level = Vec3::new(at.x, at.y, g.centre.z);
        // The point less the centre (`SUBPS` 0x007CC8C2), its squares summed on the x87 stack and stored as a float
        // (0x007CC8EB), the root stored as a float (0x007CC8F8): `distance_squared` and `distance` as they work it.
        let squared = level.distance_squared(g.centre);
        let distance = level.distance(g.centre);
        // Put on the radius only where the distance is below the stored radius (0x007CC92D `FCOMPP`, `TEST AH, 0x41`: not on
        // it, not a number) and the squared distance, summed again the same way (0x007CC956), above 1e-6 (0x007CC95E): the
        // centre plus the radius times the difference made unit (`Vector3::Normalized` 0x00451A30), each product stored as a
        // float (0x007CC993..0x007CC9A3) and added to the centre (`ADDPS` 0x007CC9C4).
        let point = if distance < g.radius && squared > NEAR_CENTRE {
            g.centre + (level - g.centre).normalized() * g.radius
        } else {
            level
        };
        let run = body_places(centre, g.radius, point.xy(), space, &self.near);
        if run.is_empty() {
            return;
        }
        for &p in &run {
            self.mark_body(p, who, distance);
        }
        // `PlaceOfPoint` (0x007CCA98) of the point at the ring's height as it stood (ESP+0x54, the `PointAtRingHeight` result).
        let place = place_of_point(centre, at.xy()) as i32;
        let h = (run.len() as i32 - 1) >> 1;
        // 0x007CCA9D to 0x007CCAB3. The run ends where a place faces away, about a quarter turn each way, so h is near 10 at
        // most and the guard places within one wrap of the ring.
        self.mark_margin(place - h - 1, place + h + 1, who);
    }

    /// `MeleeRing::MarkMargin` (0x007CB920): `id` as the guard mark (+0x14) of `MARGIN` places from `low` downward, then of
    /// `MARGIN` from `high` upward (the larger of `s_markMarginPlaces` 0x00C111D0 and `s_claimMarginPlaces` 0x00C111CC, both
    /// 1, plus one each side), each index through `WrapPlaceIndex` (0x007CAFF0), written only where the guard is free (-1,
    /// 0x007CB95C and 0x007CB9AF).
    fn mark_margin(&mut self, low: i32, high: i32, id: u32) {
        let places = (0..MARGIN).map(|k| low - k).chain((0..MARGIN).map(|k| high + k));
        for p in places {
            let p = wrap_place_index(p) as usize;
            if self.guard[p] == OBJECT_INVALID {
                self.guard[p] = id;
            }
        }
    }
}

/// Every target's rings (index 0 its own, then the meleering ones), by target. A target none has claimed
/// is not kept once its refresh has emptied its rings (the exe's `MeleeRing::Clear` 0x007CBDD0; a release alone empties
/// nothing), unless its ring is UpdateAlways (an ogre's, a dragon's, the broodmother's and the
/// archdemon's in apr_base): [`refresh_melee_ring`] makes those for their owner, whose bodies and near-only places are marked before any claim.
#[derive(Clone, Debug, Default)]
pub struct Rings {
    by_target: HashMap<u32, Vec<Ring>>,
}

impl Rings {
    /// The owner's rings destroyed, their claims, bodies and marks with them, as a model's build does first
    /// (`CCCreature::CreateMeleeRings` 0x006AC2A0 calls `MeleeRings::DestroyRings` 0x007CCC20 at 0x006AC2B4): the rings made
    /// after are the new appearance's, empty. Its own places on others' rings stay.
    pub fn destroy_rings(&mut self, owner: u32) {
        self.by_target.remove(&owner);
    }

    /// An object gone from the world: its own rings, and every place it held on others.
    pub fn forget(&mut self, object: u32) {
        self.by_target.remove(&object);
        self.release(object, None);
    }

    /// Lets go of every place the attacker holds, or only on `target`'s rings: `MeleeRings::ReleaseClaim` (0x007CC060) runs
    /// `MeleeRing::ReleaseClaim` (0x007CC000, [`Ring::release_claim`]) on each ring of one target's container (+0xB44), index 0
    /// up to its count. That is all it does: a ring left with no claimant keeps its bodies, guard and near-only marks until its
    /// owner's next refresh empties it ([`refresh_melee_ring`], `MeleeRing::Clear` 0x007CBDD0), so a claim made in between
    /// (the choice's own release at 0x007CC5E5, then its claim) still sees them.
    pub fn release(&mut self, attacker: u32, target: Option<u32>) {
        for (t, rings) in &mut self.by_target {
            if target.is_none_or(|x| x == *t) {
                for ring in rings {
                    ring.release_claim(attacker);
                }
            }
        }
    }

    /// The distinct claimants of `target`'s ring `ring` and the bearing of the middle of the first
    /// place each holds, in degrees clockwise from +Y.
    pub fn holders(&self, target: u32, ring: usize) -> Vec<(u32, f32)> {
        let mut out: Vec<(u32, f32)> = Vec::new();
        if let Some(ring) = self.by_target.get(&target).and_then(|r| r.get(ring)) {
            for (h, first) in &ring.claimants {
                if !out.iter().any(|(o, _)| o == h) {
                    out.push((*h, *first as f32 * STEP + STEP / 2.0));
                }
            }
        }
        out
    }
}

/// A bearing in degrees clockwise from +Y, in [0, 360), as `MeleeRing::PlaceOfPoint` (0x007CAF60) takes a point's: the
/// difference made unit by `Vector3::Normalized` (0x00451A30; so a point on the centre is (1, 0, 0), a bearing of 90), its
/// `Vector3::SignedAngleBetween` (0x004D4D10) with `Vector3::UnitY`, wrapped by `MeleeRing::WrapAngle` (0x007CAD20, closed at
/// 360, which no bearing reaches: [`place_of_point`]). `PointAtRingHeight` (0x007CAF30), which sets a point's z to the ring's own before the angle is taken, is the 2D
/// difference every caller here takes.
fn bearing(dx: f32, dy: f32) -> f32 {
    wrap_angle(Vec3::new(dx, dy, 0.0).normalized().signed_angle_between(Vec3::Y))
}

/// The unit direction of a ring's vertex at `angle` degrees clockwise from +Y: `MeleeRing::BuildPlaces` (0x007CB400) turns
/// `Vector3::UnitY` by `Quaternion::FromYawPitchRoll` of the angle negated, in degrees as the ring holds its step
/// (360 over the places, +0x14), through `Quaternion::RotateVector`.
fn vertex_direction(angle: f32) -> Vec2 {
    Quat::from_yaw_pitch_roll(-angle, 0.0, 0.0).rotate(Vec3::Y).xy()
}

/// `MeleeRing::PlaceMiddle` (0x007CB620): the middle of `place`'s chord, in the world. The place's two vertices (`BuildPlaces`
/// 0x007CB400: `place` and the next, the last place's second being vertex 0), each the unit direction times the ring's stored
/// `radius`, are each added to the ring's `centre` (`Math::Vector4f::Add` 0x00A38A20, CALL 0x007CB650 and 0x007CB672), the two
/// summed (`ADDPS` 0x007CB690) and the sum taken through `Vector3::DivideScalar` by 2 (0x007CB699: times the reciprocal).
fn place_middle(centre: Vec3, radius: f32, place: usize) -> Vec3 {
    let vertex = |i: usize| (vertex_direction(i as f32 * STEP) * radius).extend(0.0) + centre;
    (vertex(place) + vertex((place + 1) % PLACES)).divide_scalar(2.0)
}

/// `MeleeRing::PlaceDirection` (0x007CB6B0): the unit direction from the ring's `centre` to a place's middle
/// ([`place_middle`] 0x007CB620, with the ring's stored `radius`), the difference (`SUBPS` 0x007CB6D9) made unit by
/// `Vector3::Normalized` (0x007CB6E2).
fn place_direction(centre: Vec3, radius: f32, place: usize) -> Vec2 {
    (place_middle(centre, radius, place) - centre).normalized().xy()
}

/// `MeleeRing::PlaceFacesAway` (0x007CB700): whether `place`'s direction ([`place_direction`] 0x007CB6B0, with the ring's
/// stored `radius`) points away from `point`: the point less the ring's `centre` (`SUBPS` 0x007CB72D) made unit by
/// `Vector3::Normalized` (0x007CB736; (1, 0, 0) within a millimetre of the centre), and the two's dot product below 0. The
/// products are summed on the x87 stack unrounded, y*y' and x*x' first (0x007CB73B to 0x007CB74E), then z*z' (0x007CB750
/// to 0x007CB758; the decompile lists them in another order), and the sum stored as a float (0x007CB75A), so it is kept in
/// `f64` here: a negative sum stays negative where float products could round it to 0. The place's direction has no z (its
/// middle is at the centre's height, 0x007CB620), so its z product is a zero. The compare (`TEST AH, 0x5` then `JP` at
/// 0x007CB76D) is true on less only; a NaN is false.
fn place_faces_away(centre: Vec3, radius: f32, place: usize, point: Vec3) -> bool {
    let [px, py, pz] = place_direction(centre, radius, place)
        .extend(0.0)
        .to_array()
        .map(f64::from);
    let [tx, ty, tz] = (point - centre).normalized().to_array().map(f64::from);
    let dot = ((py * ty + px * tx) + pz * tz) as f32;
    dot < 0.0
}

/// One ring's data from the appearance (ring 0, apr_base) or the meleering row (rings 1 to 9).
#[derive(Clone, Copy, Debug)]
struct RingData {
    /// `PerSpace` (ring 0) or `Radius`, before the 1.2 + 0.1.
    space: f32,
    offset: f32,
    start: f32,
    end: f32,
    /// `MeleeRingUpdateAlways`.
    always: bool,
    /// The node the ring is centred on (`CrustID`); 0 for ring 0.
    crust: i32,
}

fn ring_data(f: &Functions<'_>, object: u32) -> RingData {
    let appearance = f.world.get(object).map_or(0, |o| o.appearance);
    let float = |column: &str| {
        f.data
            .and_then(|d| d.m2da_float(TABLE_APPEARANCE, column, appearance, ""))
    };
    // `CreateMeleeRings` (0x006AC2A0) reads ring 0's columns into zeroed locals (0x006AC2D8..0x006AC2F4), so a missing one is
    // 0; the offset is clamped to the limit either way (0x006AC346..0x006AC393), then scaled (0x006AC39E) and stored at +0x24.
    RingData {
        space: per_space(f, object),
        offset: float("MeleeRingOffset").unwrap_or(0.0).clamp(-MOST_OFFSET, MOST_OFFSET) * OFFSET_SHARE,
        start: float("MeleeRingDisabledStart").unwrap_or(0.0),
        end: float("MeleeRingDisabledEnd").unwrap_or(0.0),
        always: float("MeleeRingUpdateAlways").is_some_and(|v| v != 0.0),
        crust: 0,
    }
}

/// A creature's rings' data, ring 0 first, as `CCCreature::CreateMeleeRings` (0x006AC2A0) builds them: rings 1 to 9 from the
/// tables 125 to 133 by the appearance row (0x006AC3F0..0x006AC4D8). A table the install lacks is skipped (0x006AC409) and a
/// row with no `CrustID` ends them (0x006AC42D). The `Radius`, the arc's two ends and `MeleeRingUpdateAlways` are read into the
/// same locals ring 0's personal space, ends and flag were read into, never cleared between rings: a column a row lacks keeps
/// the ring before's value (ring 0's personal space for the radius). A ring 1 to 9's offset is the constructor's 0
/// (`MeleeRing::MeleeRing` 0x007CBF30; +0x24 is not written).
///
/// Left: ring N is `MeleeRings::At(N)` (0x006AC489), which would fill the index of a table skipped before a present one with a
/// ring never built (`MeleeRings::At` 0x007CCC30: no places, radius 0). The exe's own claim cannot walk such a ring
/// (`MeleeRing::Claim` 0x007CC2B0 tries a place before it tests the count, and a ring with none gives it the static default
/// place pointer at 0x00C35568), so the game's tables leave no gap before a present one (the dragons' are `meleering1` on, crust
/// nodes 40 to 43); here the rings are in the order their tables are found.
fn ring_datas(f: &Functions<'_>, object: u32) -> Vec<RingData> {
    let first = ring_data(f, object);
    let mut out = vec![first];
    let appearance = f.world.get(object).map_or(0, |o| o.appearance);
    let Some(data) = f.data else {
        return out;
    };
    let mut last = RingData { offset: 0.0, ..first };
    for n in 1..=MOST_RINGS {
        let table = TABLE_MELEERING + n;
        if data.m2da_rows(table, "").is_none() {
            continue;
        }
        let Some(crust) = data.m2da_int(table, "CrustID", appearance, "") else {
            break;
        };
        let float = |column: &str, kept: f32| data.m2da_float(table, column, appearance, "").unwrap_or(kept);
        last = RingData {
            space: float("Radius", last.space),
            offset: 0.0,
            start: float("MeleeRingDisabledStart", last.start),
            end: float("MeleeRingDisabledEnd", last.end),
            always: data
                .m2da_float(table, "MeleeRingUpdateAlways", appearance, "")
                .map_or(last.always, |v| v != 0.0),
            crust,
        };
        out.push(last);
    }
    out
}

/// A ring placed: its centre (`0x006A3060`: the anchor plus the offset along the facing) and stored
/// radius (`0x007CB400`: space + 1.2 + 0.1), with its data.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Geom {
    pub(crate) centre: Vec3,
    radius: f32,
    data: RingData,
}

/// What `CCCreature::UpdateMeleeRingCentre` (0x006A3060) makes a creature's ring centres from, as it stood when they were last
/// made: its place (+0x120), its orientation vector (+0x130) and its crust nodes. The exe stores each ring's centre (the ring's
/// +0..+0xC); a ring's centre is a fixed function of these and the ring's own row (its offset and node), so keeping them keeps
/// the centres. Made by [`update_melee_ring_centre`]; the rings are placed from it until it is made again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RingAnchor {
    position: Vec3,
    orientation: Vec3,
    crust_nodes: Vec<(i32, Vec3)>,
}

/// `CCCreature::UpdateMeleeRingCentre` (0x006A3060) over every ring of `creature`: its centres made again from where it stands
/// now. The exe's callers: the client update (`RefreshIsInParty` 0x006BD4D0, CALL 0x006BD5F4, after the throttle), the
/// owner's `RefreshMeleeRing` for a creature whose visible byte (+0x1AC) is clear (CALL 0x006AC54C) and `CreateMeleeRings`
/// (CALL 0x006AC4F9, at the model's build).
pub fn update_melee_ring_centre(world: &mut crate::world::World, creature: u32) {
    if let Some(o) = world.get_mut(creature) {
        o.creature.ring_anchor = Some(RingAnchor {
            position: o.position,
            orientation: o.orientation,
            crust_nodes: o.creature.crust_nodes.clone(),
        });
    }
}

/// Every ring of `target`, placed. Ring N's anchor is the creature's first crust node of its id, else its position, as they
/// stood when its centres were last made ([`RingAnchor`]; `0x006A3060`, DAOLib dev/TURN_BASED.md). A creature whose centres
/// were never made is placed where it stands, as `CreateMeleeRings` (CALL 0x006AC4F9) makes them when its model is built.
pub(crate) fn ring_geoms(f: &Functions<'_>, target: u32) -> Vec<Geom> {
    let Some(t) = f.world.get(target) else {
        return Vec::new();
    };
    let now;
    let anchor = match &t.creature.ring_anchor {
        Some(a) => a,
        None => {
            now = RingAnchor {
                position: t.position,
                orientation: t.orientation,
                crust_nodes: t.creature.crust_nodes.clone(),
            };
            &now
        }
    };
    // `CCCreature::UpdateMeleeRingCentre` (0x006A3060): the anchor plus the ring's offset (+0x24) times the orientation
    // vector (+0x130) as it is, its z too (0x006A3112..0x006A3142).
    let Vec3 { x: fx, y: fy, z: fz } = anchor.orientation;
    ring_datas(f, target)
        .into_iter()
        .map(|data| {
            let Vec3 { x: ax, y: ay, z: az } = anchor
                .crust_nodes
                .iter()
                .find(|(id, _)| data.crust != 0 && *id == data.crust)
                .map_or(anchor.position, |(_, at)| *at);
            Geom {
                centre: Vec3::new(ax + fx * data.offset, ay + fy * data.offset, az + fz * data.offset),
                radius: ring_radius(data.space),
                data,
            }
        })
        .collect()
}

/// A creature's slot 29 point as asked with `from` (`CCCreature` slot 29, `CCCreature::GetStrikePoint` `0x006A4EA0`, DAOLib dev/TURN_BASED.md): its
/// position, overridden by the centre of the first ring in the order of `|from - centre| - radius` (`MeleeRings::NearestUsableRing` `0x007CC1A0`, the sort
/// `0x007CBCA0`, as [`melee_ring_spot`]'s) whose disabled arc is under 360 (`MeleeRing::ArcLength` `0x007CAD50`, as `0x007CC2B0`'s); the position
/// where none is usable. One source with the rings the approach claims. A placeable's slot 29 is its own
/// (`CCPlaceable::GetStrikePoint` 0x0074D580, [`crate::game::combat::attack::line_of_sight::placeable_strike_point`]); every other object
/// keeps the base `CCObject::GetStrikePoint` (0x0069A090): its position (+0x120..+0x128), whatever `from` is.
pub fn striking_point(f: &Functions<'_>, target: u32, from: Vec3) -> Vec3 {
    let Some(t) = f.world.get(target) else {
        return from;
    };
    match t.kind {
        crate::world::state::object::ObjectType::Creature => {
            nearest_usable_ring(f, target, from).map_or(t.position, |(centre, _)| centre)
        }
        crate::world::state::object::ObjectType::Placeable => {
            crate::game::combat::attack::line_of_sight::placeable_strike_point(t)
        }
        _ => t.position,
    }
}

/// `MeleeRings::NearestUsableRing` (0x007CC1A0) as [`striking_point`] takes it: the centre of the nearest usable ring of
/// `target` from `from` and its radius, none where no ring is usable.
pub fn nearest_usable_ring(f: &Functions<'_>, target: u32, from: Vec3) -> Option<(Vec3, f32)> {
    let mut best: Option<(f32, Vec3, f32)> = None;
    for g in ring_geoms(f, target) {
        // 0x007CC259..0x007CC269: a ring whose disabled arc is a full turn or more is skipped; one whose arc is not a number is
        // taken (the unordered compare sets the bit 0x007CC266 tests, as "below" does).
        if arc_length(g.data.start, g.data.end) >= FULL_TURN {
            continue;
        }
        let d = from.distance(g.centre) - g.radius;
        // The sort is stable: the first of equal keys, the lower ring, wins.
        if best.is_none_or(|(b, _, _)| d < b) {
            best = Some((d, g.centre, g.radius));
        }
    }
    best.map(|(_, centre, radius)| (centre, radius))
}

/// The places a ring's disabled arc closes (`MeleeRing::MarkDisabledArc` `0x007CB240`; `MeleeRing::ClearDisabled` `0x007CB180`, which zeroes
/// every disabled byte first, is that the answer is built fresh here each time; `FloorToPlace` `0x007CAE30` floors the start, `CeilToPlace`
/// `0x007CAE80` ceils the count; the indices wrap by [`wrap_place_index`] `0x007CAFF0`), the facing `face` a bearing: ceil(span / 9) from
/// floor(wrap360(Start + F) / 9), span = End - Start (+ 360 if negative). A span of 360 or more is not refused here: its count is
/// 40 or more and closes every place, unless the count's low dword is under 40 (a span past 9 * 2^32, or one `CeilToPlace` gives 0
/// for, infinite or past 64 bits), which closes only that many. Whether the ring is used at all is the claim's own test
/// (`0x007CC2B0`, [`claim_in_ring`]).
fn disabled_places(data: &RingData, face: f32) -> [bool; PLACES] {
    let span = arc_length(data.start, data.end);
    let mut closed = [false; PLACES];
    let first = floor_to_place(wrap_angle(data.start + face));
    // The end is the first place plus the count in 32 bits (0x007CB2AB), compared unsigned (0x007CB2B0, 0x007CB2D5): a negative
    // span's count, near 2^32, either wraps the end below the first place, closing none, or runs on past every place. No more
    // than 40 are distinct, so the walk stops there.
    let end = first.wrapping_add(ceil_to_place(span));
    for index in (first..end).take(PLACES) {
        closed[wrap_place_index(index as i32) as usize] = true;
    }
    closed
}

/// A full turn in degrees, the `MeleeRing::WrapAngle` range's top (the 360 passed to `Angle::Wrap`, CALL 0x007CAD3D).
const FULL_TURN: f32 = 360.0;

/// `MeleeRing::FloorToPlace` (0x007CAE30): the place an angle in degrees falls in, `floor(degrees / 9)` (the ring's degrees per
/// place, +0x14), the quotient a float (0x007CAE3D), floored (`floor` 0x008E6110) and truncated to 64 bits (0x007CAE6B), its low
/// dword returned: 360 is place 40, left for the caller to wrap (`WrapPlaceIndex` 0x007CAFF0); one not a number is the integer
/// indefinite's low dword, 0, as the cast's own 0 is. Every caller (0x007CAFE4, 0x007CB2A4, 0x007CC515) wraps the angle through
/// `WrapAngle` first, so it is in [0, 360] or not a number: a count past 64 bits, where `FISTP` stores the indefinite and the
/// cast saturates, is not reached. The control word set to truncate (0x007CAE55..0x007CAE67) and the float round trip
/// (0x007CAE4D) change nothing of a floored float, a whole number already.
pub fn floor_to_place(degrees: f32) -> u32 {
    (degrees / STEP).floor() as i64 as u32
}

/// `MeleeRing::WrapPlaceIndex` (0x007CAFF0): a place index brought into the ring's 40 (+0x4C, the count of its places). A
/// negative one has the count added once (0x007CAFFB), so -1 is 39 but -41 stays -1, out of range; one past the last is
/// taken modulo the count (`IDIV` 0x007CB008), so 40 is 0 and 85 is 5. Callers bounds-check what comes back
/// (0x007CB2BF), so a still-negative index names no place.
pub fn wrap_place_index(index: i32) -> i32 {
    let count = PLACES as i32;
    if index < 0 {
        index + count
    } else if index > count - 1 {
        index % count
    } else {
        index
    }
}

/// `MeleeRing::PlaceFree` (0x007CAED0): a place is free to `attacker` when it is not in the disabled arc (+8, 0x007CAED4),
/// not near-only (+9) unless `near_ok` (the claim's `dist < den`, the attacker inside the stand radius, `MeleeRing::Claim`
/// 0x007CC2B0), and each of its `holders` — the perceived body (+0xC), guard (+0x14), margin (+0x1C) and claim (+0x18) — is
/// nobody or the attacker itself.
pub fn place_free(disabled: bool, near: bool, holders: [u32; 4], attacker: u32, near_ok: bool) -> bool {
    !disabled && (!near || near_ok) && holders.iter().all(|&h| h == OBJECT_INVALID || h == attacker)
}

/// `MeleeRing::CeilToPlace` (0x007CAE80): the places an arc of `degrees` reaches into, `ceil(degrees / 9)` (the ring's degrees
/// per place, +0x14), the quotient a float (0x007CAE8D), ceiled (`ceil` 0x008E51D0) and stored to a float again (0x007CAE9D, a
/// whole number already, so unchanged), then truncated to 64 bits (`FISTP` under the control word set to truncate,
/// 0x007CAEA5..0x007CAEBB) and its low dword returned: a negative count is its two's complement, -1 is 0xFFFFFFFF. A quotient
/// not a number, or one past what 64 bits hold, is the integer indefinite (0x8000000000000000), whose low dword is 0.
pub fn ceil_to_place(degrees: f32) -> u32 {
    /// 2^63, the first magnitude a 64-bit `FISTP` cannot hold.
    const TWO_POW_63: f32 = 9_223_372_036_854_775_808.0;
    let q = (degrees / STEP).ceil();
    if q.is_nan() || q >= TWO_POW_63 || q < -TWO_POW_63 {
        return 0;
    }
    q as i64 as u32
}

/// `MeleeRing::ArcLength` (0x007CAD50): the degrees clockwise from `start` to `end`. Where the end is below the start
/// (0x007CAD64..0x007CAD6B) it is `(360 - start) + end`, summed wider than a float and rounded to one once (0x007CAD6D..0x007CAD75);
/// else, equal ends, an end above, or either not a number (the unordered compare jumps too), it is `end - start` as a float
/// (0x007CAD60), so equal ends are no arc and 0 to 360 is a whole turn.
pub fn arc_length(start: f32, end: f32) -> f32 {
    if end < start {
        ((f64::from(FULL_TURN) - f64::from(start)) + f64::from(end)) as f32
    } else {
        end - start
    }
}

/// `MeleeRing::WrapAngle` (0x007CAD20) over `Angle::Wrap(v, 0, 360)` (CALL 0x007CAD3D): 360 is added while the angle is below 0 and
/// taken off while it is above 360, so the range is closed, [0, 360]: an angle of 360, or a positive multiple of it, stays 360
/// (not 0), which makes a full arc of 360 degrees a span of 360. Each turn is added or taken off as a float, one at a time, as
/// `Angle::Wrap` stores it (0x004EDD93, 0x004EDDC8); an angle not a number is kept (0x004EDD8B, 0x004EDDBB).
pub fn wrap_angle(angle: f32) -> f32 {
    crate::math::angle::wrap_degrees(angle, 0.0, FULL_TURN)
}

/// The bearing of a creature's facing (clockwise from +Y, like the places), here from 0 to 360: `SignedAngleBetween`
/// (0x004D4D10) of its orientation vector (+0x130) and `Vector3::UnitY`, as `RefreshMeleeRing` (0x006AC5BF), the place
/// finder (0x007CAF60) and `GetCreaturesInMeleeRing` (0x006712F0) take it. Its size is `AngleBetweenUnit` (0x004D4B80),
/// acos of the 3-D dot not normalized, so acos(y): the yaw only for a horizontal unit vector; a tilted or short one is
/// another angle, and (0, 0, 0) is +90 (DAOLib dev/TURN_BASED.md, "The angle's sign"). The places wrap it to 0..360 as
/// they use it (`WrapAngle` 0x007CAD20), so the range is not seen.
pub fn ring_facing(o: &crate::world::state::object::Object) -> f32 {
    // Wrapped as the places wrap it (`WrapAngle` 0x007CAD20).
    o.orientation.signed_angle_between(Vec3::Y).rem_euclid(360.0)
}

/// The stand radius `MeleeRing::Claim` (0x007CC2B0) works from: the ring's stored radius less 0.1 (`FSUB double [0x00AE7D70]`
/// at 0x007CC2FE, the double [`RADIUS_PAD`] widens to), plus the attacker's personal space, plus its ring offset, summed on the
/// x87 stack and stored as a float once (0x007CC313).
pub fn stand_radius(radius: f32, space: f32, offset: f32) -> f32 {
    ((f64::from(radius) - f64::from(RADIUS_PAD)) + f64::from(space) + f64::from(offset)) as f32
}

/// The places each side of the one under a creature of width `space` that its run takes on a ring whose stand radius is
/// `den` ([`stand_radius`]): the m of the run's 1 + 2m (`0x007CB9E0`). The run is free as a whole in [`claim_in_ring`]
/// (`MeleeRing::RunFree` `0x007CB010`: places c+k and c-k free for k up to half the run, with the place itself).
fn run_half(centre: Vec3, radius: f32, space: f32, den: f32) -> i32 {
    // The width `MeleeRing::Claim` passes (0x007CC317..0x007CC320): the ring's radius over the stored stand radius, times the
    // personal space, unrounded on the x87 stack and stored as a float.
    let width = (f64::from(radius) / f64::from(den) * f64::from(space)) as f32;
    // The run is 1 + 2m places (`uVar3 - 1 >> 1` of the claim's marking loop).
    (width_in_places(centre, radius, width) as i32 - RUN_CENTRE) / RUN_PER_COVERED
}

/// `MeleeRing::WidthInPlaces` (0x007CB9E0): a run of places, 1 + 2 per further place whose triangle a circle of `width` about
/// the ring's point on place 0 covers (`PlaceCoveredByCircle` 0x007CB790, called at 0x007CBA65, [`place_covered_by_circle`]),
/// from place 1 up to the first that it does not (0x007CBA6C) or the last (0x007CBA77). The point is the ring's stored
/// `radius` times `PlaceDirection` (0x007CB6B0) of place 0, each product rounded to a float (0x007CBA2B to 0x007CBA3B), added
/// to the ring's `centre` (`ADDPS` 0x007CBA44): the ring where it stands, not at the origin.
pub fn width_in_places(centre: Vec3, radius: f32, width: f32) -> u32 {
    let point = place_direction(centre, radius, 0) * radius + centre.xy();
    let mut count = RUN_CENTRE as u32;
    for place in 1..PLACES {
        if !place_covered_by_circle(centre.xy(), radius, place, point, width) {
            return count;
        }
        count += RUN_PER_COVERED as u32;
    }
    count
}

/// `MeleeRing::PlaceCoveredByCircle` (0x007CB790): the circle of `width` about `point` meets an edge of the triangle of the ring's
/// centre and the place's two vertices, or the point lies in that triangle. The vertices are the ring's own (`BuildPlaces`
/// 0x007CB400: `place` and the next, the last place's second being vertex 0), each the unit direction times the ring's stored
/// `radius`, added to the `centre` (`Math::Vector4f::Add` 0x00A38A20, CALL 0x007CB7BC and 0x007CB7DE). The edges are tried in
/// turn, centre to the first vertex, the first to the second, the second back to the centre (`Geometry::SegmentMeetsCircle`
/// 0x004EB240, CALL 0x007CB7F4, 0x007CB81C and 0x007CB836, [`touches_edge`]), then the triangle
/// (`Geometry::PointInTriangle` 0x004EB070, CALL 0x007CB84E, [`point_in_triangle`]).
pub fn place_covered_by_circle(centre: Vec2, radius: f32, place: usize, point: Vec2, width: f32) -> bool {
    let vertex = |i: usize| centre + vertex_direction(i as f32 * STEP) * radius;
    let (e0, e1) = (vertex(place), vertex((place + 1) % PLACES));
    let (c, q) = (centre.extend(0.0), point.extend(0.0));
    [
        (c, e0.extend(0.0)),
        (e0.extend(0.0), e1.extend(0.0)),
        (e1.extend(0.0), c),
    ]
    .iter()
    .any(|&(a, b)| touches_edge(a, b, q, width))
        || point_in_triangle(point, centre, e0, e1)
}

/// `MeleeRingSpot` (`0x006A8EE0`, then the choice `0x007CC5B0`): the place on one of `target`'s rings for
/// `attacker`, in x and y, claimed when `claim` is set (letting go of its other places first) or only found.
/// The rings are tried by the attacker's distance to the ring's centre less its radius, nearest first, the
/// first that gives a place winning. `fits` is the host's half of `MeleeRing::PointFits` (0x007CB0E0): the height of the
/// walk grid's cell under a point (`GetCellHeight` 0x00A473A0) where the grid's circle of the radius given about it is clear
/// (`CircleClear` 0x00A46FC0), none where it is not; the slope between the ring's centre and the point is tested here
/// ([`point_fits`]). The radius is always the attacker's own personal space (its slot 39, read by `MeleeRingSpot` 0x006A8EE0
/// at 0x006A8F47 and handed down to `PointFits`): the space a caller passes the virtual is never read.
/// None where no ring has a run of places free that fits: the approach's -5, `COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`.
pub fn melee_ring_spot(
    f: &mut Functions<'_>,
    attacker: u32,
    target: u32,
    claim: bool,
    fits: &dyn Fn(Vec2, f32) -> Option<f32>,
) -> Option<Vec2> {
    melee_ring_place(f, attacker, target, claim, RingFit::By(fits)).map(Vec3::xy)
}

/// Where a ring's place is fitted (`MeleeRing::PointFits` 0x007CB0E0's grid half): on the walk grid of the attacker's area as
/// it stands when the place is tried ([`ring_fits`]), or by the caller's own answer.
#[derive(Clone, Copy)]
pub enum RingFit<'a> {
    /// The world's walk grid of the attacker's area.
    WalkGrid,
    /// A given answer: the height under a point whose circle of the radius is clear, none where it is not.
    By(&'a dyn Fn(Vec2, f32) -> Option<f32>),
}

impl RingFit<'_> {
    fn fits(self, world: &World, attacker: u32, at: Vec2, space: f32) -> Option<f32> {
        match self {
            RingFit::WalkGrid => ring_fits(world.walk_grid_of(attacker), at, space),
            RingFit::By(fits) => fits(at, space),
        }
    }
}

/// [`melee_ring_spot`] with the place's height: `MeleeRing::StandPoint` (0x007CBA90) answers the point `PointFits` passed, whose
/// z it set to the ground cell's height (0x007CB10E), so the place stands on the ground under it.
pub fn melee_ring_place(
    f: &mut Functions<'_>,
    attacker: u32,
    target: u32,
    claim: bool,
    fits: RingFit<'_>,
) -> Option<Vec3> {
    // `CCCreature::MeleeRingSpot` (0x006A8EE0) finds the attacker by `GetCreatureById` (0x005D58C0, the object's type 6 only):
    // an id naming no creature claims nothing (0x006A8EFC). The space and offset are the attacker's own (its slot 0x9C
    // `PersonalSpace`, its ring 0's +0x24), as `ring_data` reads them.
    let from = f
        .world
        .get(attacker)
        .filter(|a| a.kind == crate::world::state::object::ObjectType::Creature)?
        .position;
    let geoms = ring_geoms(f, target);
    if geoms.is_empty() {
        return None;
    }
    let face = ring_facing(f.world.get(target)?);
    let ar = ring_data(f, attacker);
    // Asking to claim lets go of the attacker's places on this target's rings first (`MeleeRings::ClaimNearest` 0x007CC5B0 runs
    // `MeleeRings::ReleaseClaim` 0x007CC060 on its own container, the target's +0xB44, at 0x007CC5E5); its places on another
    // target's rings stay until that command ends. A find alone ignores its own.
    if claim {
        f.world.melee.release(attacker, Some(target));
    }
    let mut rings = f.world.melee.by_target.get(&target).cloned().unwrap_or_default();
    rings.resize_with(geoms.len(), Ring::default);
    // The rings by distance from the attacker to the centre (z too) less the radius, nearest first, ties in
    // ring order (`0x007CBCA0`, the sort `0x007CC0B0`).
    let mut order: Vec<(usize, f32)> = geoms
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let d = from.distance(g.centre);
            (i, d - g.radius)
        })
        .collect();
    order.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (i, _) in order {
        // Every point is fitted with the attacker's own personal space (0x006A8F47 down to `PointFits` 0x007CB0E0).
        let world = &*f.world;
        let fit = |p: Vec2| fits.fits(world, attacker, p, ar.space);
        if let Some(point) = claim_in_ring(&mut rings[i], &geoms[i], face, attacker, from, &ar, claim, &fit) {
            if claim {
                f.world.melee.by_target.insert(target, rings);
            }
            return Some(point);
        }
    }
    None
}

/// One ring's claim (`MeleeRing::Claim` `0x007CC2B0`): the place under the attacker, then -1, +1, -2, +2, ..., the first with a
/// free run that fits. On a claim the ring is marked, otherwise left as it is. A disabled arc of a full turn or more answers
/// none at once; one not a number goes on (0x007CC2E2 `TEST AH, 0x1`: only an ordered 360 or more leaves).
///
/// Left, none of it seen in the game:
/// - 0x007CC453 (`JBE`): the exe's counter runs to 41, and its 41st try, c0 + 20, is the place of the 40th, c0 - 20
///   (`WrapPlaceIndex` 0x007CAFF0), which has just failed on the same ring; the walk here ends at 40.
/// - 0x007CC464: the found place is never -1, c0 being one of the 40 (`PlaceOfPoint` 0x007CAF60) and the offset within 20.
/// - 0x007CC3CF, 0x007CC48E: the fall back to the static default place (0x00C35568) needs an index past the ring's count,
///   which a wrapped index of a built ring of 40 never is.
/// - 0x007CC4D2: the plain `push_back` cannot list the attacker twice, the only caller (`MeleeRings::ClaimNearest`
///   0x007CC5B0) having released it on this container first (0x007CC5E5); the retain before the push here gives the same list.
/// - `MeleeRing::RunFree` (0x007CB010) tests c + k before c - k and stops at the first place taken; `PlaceFree` (0x007CAED0)
///   only reads, so the order is not seen and the run is tested here from c - m up.
fn claim_in_ring(
    ring: &mut Ring,
    g: &Geom,
    face: f32,
    attacker: u32,
    from: Vec3,
    ar: &RingData,
    claim: bool,
    fits: &dyn Fn(Vec2) -> Option<f32>,
) -> Option<Vec3> {
    // A ring whose disabled arc is a full turn or more answers false at once.
    if arc_length(g.data.start, g.data.end) >= FULL_TURN {
        return None;
    }
    let disabled = disabled_places(&g.data, face);
    let centre = g.centre.xy();
    // The stand radius and the run's width in places.
    let den = stand_radius(g.radius, ar.space, ar.offset);
    let m = run_half(g.centre, g.radius, ar.space, den);
    // The attacker at the ring's height (`PointAtRingHeight` 0x007CAF30) less the centre (`SUBPS` 0x007CC346), its squares
    // summed and stored as a float, the root stored as a float (0x007CC34E..0x007CC388): the distance in plan.
    let dist = from.xy().distance(centre);
    let c0 = place_of_point(centre, from.xy()) as i32;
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
        // `WrapPlaceIndex` (0x007CAFF0): c0 + off is within 20 of [0, 40] and the run within 19 of c, one wrap each way.
        let c = wrap_place_index(c0 + off);
        let run: Vec<usize> = (-m..=m).map(|k| wrap_place_index(c + k) as usize).collect();
        if !run.iter().all(|&p| ring.place_free(p, &disabled, attacker, den > dist)) {
            continue;
        }
        // The byte argument `nearOK` is the claim's own dist < den (0x007CC38C..0x007CC39D, `TEST AH, 0x41`: false where
        // either is not a number), the distance and the stand radius the two radii (0x007CC425, 0x007CC42D).
        let Some(point) = stand_point(g.centre, g.radius, c as usize, dist, den, den > dist, fits) else {
            continue;
        };
        if claim {
            for &p in &run {
                ring.claim[p] = attacker;
            }
            // The margin from the place below the run and the place above it (0x007CC4B5 to 0x007CC4C6).
            ring.mark_claim_margin(c - m - 1, c + m + 1, attacker);
            let first = run.iter().copied().min().unwrap_or(0);
            ring.claimants.retain(|(h, _)| *h != attacker);
            ring.claimants.push((attacker, first));
        }
        return Some(point);
    }
    None
}

/// The share of the span from the attacker to the stand radius that `MeleeRing::StandPoint` steps inward by
/// (`s_standPointStepFraction`, the float at `0x00C111D4`, 0x007CBB3C; DAOLib dev/TURN_BASED.md, "Melee ring: bodies, the
/// stand point's retry").
const STAND_POINT_STEP_FRACTION: f32 = 0.1;
/// The least step `MeleeRing::StandPoint` takes inward (`s_standPointMinStep`, the float at `0x00C111D8`, 0x007CBB44), a
/// floor on [`STAND_POINT_STEP_FRACTION`]'s share.
const STAND_POINT_MIN_STEP: f32 = 0.01;

/// `MeleeRing::StandPoint` (0x007CBA90): the point a place of the ring is stood on. It tries the point at `far` along
/// place `place`'s direction from the centre ([`place_direction`], `MeleeRing::PlaceDirection` 0x007CB6B0) with
/// [`point_fits`]; where that does not fit and `near_ok` is set, it steps inward by
/// max([`STAND_POINT_STEP_FRACTION`] * (far - near), [`STAND_POINT_MIN_STEP`]) from far - step, trying each radius while it
/// is over `near` (0x007CBB73 and 0x007CBBD6, `TEST AH, 0x41`: r <= near stops). Answers the first point that fits.
pub fn stand_point(
    centre: Vec3,
    radius: f32,
    place: usize,
    near: f32,
    far: f32,
    near_ok: bool,
    fits: &dyn Fn(Vec2) -> Option<f32>,
) -> Option<Vec3> {
    let direction = place_direction(centre, radius, place);
    let at = |r: f32| point_fits(centre, centre.xy() + direction * r, fits);
    if let Some(point) = at(far) {
        return Some(point);
    }
    if !near_ok {
        return None;
    }
    // The share is taken on the x87 stack, the difference and product unrounded (0x007CBB3A, 0x007CBB42), and compared
    // with the floor before it is stored as a float (0x007CBB4A, 0x007CBB5B): the floor unless it is below the share,
    // so a share that is not a number gives the floor.
    let share = f64::from(STAND_POINT_STEP_FRACTION) * (f64::from(far) - f64::from(near));
    let step = if f64::from(STAND_POINT_MIN_STEP) < share {
        share as f32
    } else {
        STAND_POINT_MIN_STEP
    };
    let mut r = far - step;
    while r > near {
        if let Some(point) = at(r) {
            return Some(point);
        }
        r -= step;
    }
    None
}

/// `MeleeRing::PointFits` (0x007CB0E0) of a point on the ring whose centre is `centre`: the point takes the height of the walk
/// grid's cell under it (`GetCellHeight`, CALL 0x007CB103, stored at 0x007CB10E); it fits where the elevation of
/// `Vector3::Normalized` of the point less the centre (0x004EE5A0, CALL 0x007CB12D) is at most 60 degrees in size (0x007CB13F
/// against the double at 0x00B03BF8, `TEST AH, 0x41` at 0x007CB147) and the grid's circle about it is clear (`CircleClear`,
/// CALL 0x007CB15E). `fits` is the host's cell height where the circle is clear. Answers the point with that height.
fn point_fits(centre: Vec3, p: Vec2, fits: &dyn Fn(Vec2) -> Option<f32>) -> Option<Vec3> {
    let z = fits(p)?;
    let Vec3 { x: cx, y: cy, z: cz } = centre;
    // `Vector3::Normalized` (0x00451A30) gives (1, 0, 0), level, for a vector within a millimetre.
    let slope = Vec3::new(p.x - cx, p.y - cy, z - cz).normalized().elevation();
    (slope.abs() <= SLOPE_DEGREES).then_some(Vec3::new(p.x, p.y, z))
}

/// `Geometry::PointInTriangle` (0x004EB070), in x and y: `u.cross(v) = u.x v.y - u.y v.x` and the point is in when `(p - a).cross(/// b - a)`, `(p - b).cross(c - b)` and `(p - c).cross(a - c)` are all at least 0 (the edges count as inside; only one winding
/// can hold a point). The ring's places run clockwise from +Y, so centre, vertex, next vertex is the winding that does.
/// Only a product below 0 is outside: a product that is not a number passes each test (0x004EB0A3 `TEST AH, 0x41` and
/// 0x004EB0D1, 0x004EB0F4 `JNP` all take unordered as at least 0). The products stay on the x87 stack unrounded: f64 here.
/// Also `WalkGrid::triangle_clear`'s test (`Pathfinding::Grid::TriangleClear` 0x00A471E0, 0x00A47353).
pub fn point_in_triangle(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let d = |x: f32, y: f32| f64::from(x) - f64::from(y);
    let cross = |o: Vec2, u: Vec2, v: Vec2| d(p.x, o.x) * d(v.y, u.y) - d(v.x, u.x) * d(p.y, o.y);
    let holds = |x: f64| x >= 0.0 || x.is_nan();
    holds(cross(a, a, b)) && holds(cross(b, b, c)) && holds(cross(c, c, a))
}

/// `MeleeRing::PlaceOfPoint` (0x007CAF60): the place under a point's [`bearing`] from the ring's centre, the point at the
/// ring's height (every caller levels it first, `PointAtRingHeight` 0x007CAF30), floored to its place (`FloorToPlace`
/// 0x007CAE30). `WrapAngle` is closed at 360, but no bearing gets there: the least angle below 0 that `SignedAngleBetween`
/// gives is acos of the float under 1, about -0.02 degrees, and 360 added to it is a float under 360; so the place is one of
/// the 40. Where the attacker's place starts a claim (`Claim` 0x007CC2B0) and a body's run starts (0x007CC870, 0x007CC730).
pub fn place_of_point(centre: Vec2, at: Vec2) -> u32 {
    floor_to_place(bearing(at.x - centre.x, at.y - centre.y))
}

/// The places a body at `point` covers (`MeleeRing::PlacesCoveredBy` `0x007CC730`), `point` as `MarkPerceivedBody` (0x007CC870,
/// [`Ring::mark_perceived_body`]) hands it, already put on the radius where it lay inside: none unless the point is, in x and
/// y, within the ring's stored radius plus `width` (its PersonalSpace) of the ring's centre, the bound included
/// (`0x004EB340`); else the place under its bearing and the ones up and down from it, each way until a place
/// is turned away by `0x007CB700` (normalize(the place's middle, `0x007CB620`: the mean of its two vertices) against
/// normalize(the point less the ring's centre): a negative dot product) or by `0x007CB790` (not covered: the body's circle,
/// `width` about the point, meets none of the edges of the triangle of the ring's centre and the place's two vertices,
/// `0x004EB240`: an end strictly inside the circle or the nearest point within the segment at most `width` away, and the
/// point is not inside that triangle, `point_in_triangle`). Each way also stops at a near-only place (+9); the place under the
/// bearing is taken whatever it is. The walk has no cap: with every place covered it lists up to 2n - 1 places, repeats and
/// all. The places in the walk's order: the place under the bearing, the up run, then the down run.
fn body_places(centre: Vec2, radius: f32, point: Vec2, width: f32, near: &[bool; PLACES]) -> Vec<usize> {
    // `PlacesCoveredBy` tests the point it is given (0x007CC74A), the one `MarkPerceivedBody` has put on the radius or left
    // where it stands (0x007CC9F5), against the ring's stored radius plus the body's width (0x004EB340).
    if !point.within_radius(width, centre, radius) {
        return Vec::new();
    }
    // `PlaceOfPoint` (0x007CAF60) of the point the walk is given.
    let c = place_of_point(centre, point) as i32;
    let n = PLACES as i32;
    // `PlaceFacesAway` (0x007CB700) of the point at the ring's height, then `PlaceCoveredBy` (0x007CB790).
    let turned_away = |p: i32| {
        let p = wrap_place_index(p);
        if place_faces_away(centre.extend(0.0), radius, p as usize, point.extend(0.0)) {
            return true;
        }
        !place_covered_by_circle(centre, radius, p as usize, point, width)
    };
    // The place under the bearing, then the up run, then the down run, each appended (`push_back` 0x007CC7B3 and 0x007CC851).
    // `WrapPlaceIndex` (0x007CAFF0): c is in [0, 40], so c ± k (k < 40) is within one wrap of the ring.
    let mut run = vec![wrap_place_index(c) as usize];
    for dir in [1, -1] {
        for k in 1..n {
            let p = wrap_place_index(c + dir * k) as usize;
            if near[p] || turned_away(c + dir * k) {
                break;
            }
            run.push(p);
        }
    }
    run
}

/// The host's walk grid as `RefreshMeleeRing` (`0x006AC510`) asks it for a ring's walls: `ring_clear(centre, radius)` is
/// `0x00A46FC0(area, centre, radius, 0, 0)` (no cell of kind 7 or 8 and up about the centre: the whole ring is open), and
/// `wedge_clear([centre, v_i, v_i+1])` is `0x00A471E0` (no such cell's middle in the place's triangle, by
/// `Geometry::PointInTriangle` `0x004EB070`). Both answer false where the area has no walk grid or one of no cells
/// (0x00A46FE0, 0x00A4720E), so every place the arc leaves open is near-only there. `cell_height(at)` is `Pathfinding::World::GetCellHeight` (`0x00A473A0`: the height of the walk grid's cell the
/// point is in, by `RowOfPoint`, `ColumnOfPoint` and `CellHeight`), 0 where the level has no walk grid or the point is off
/// it (0x00A473EA `FLDZ`, `CellHeight` 0x00A49316), as the exe has it: the slope pass then reads a ring above z 0 against
/// the ground at 0.
pub struct RingWalls<'a> {
    pub ring_clear: &'a dyn Fn(Vec2, f32) -> bool,
    pub wedge_clear: &'a dyn Fn([Vec2; 3]) -> bool,
    pub cell_height: &'a dyn Fn(Vec2) -> f32,
}

/// Where a ring's walls are read: the walk grid of the owner's area in the world, as it stands at the refresh, or walls
/// given.
#[derive(Clone, Copy)]
pub enum Walls<'a> {
    WalkGrid,
    Given(&'a RingWalls<'a>),
}

fn open_ring(_: Vec2, _: f32) -> bool {
    true
}

fn open_wedge(_: [Vec2; 3]) -> bool {
    true
}

fn no_height(_: Vec2) -> f32 {
    0.0
}

impl RingWalls<'static> {
    /// No walls anywhere and every cell's height 0 (`GetCellHeight` with no walk grid, 0x00A473EA): no place is near-only
    /// for a ring at z 0.
    pub fn open() -> Self {
        Self {
            ring_clear: &open_ring,
            wedge_clear: &open_wedge,
            cell_height: &no_height,
        }
    }
}

/// The melee ring's slope limit: a place whose middle is more than this many degrees above or below the ring's centre is
/// near-only (`RefreshMeleeRing`, the double at 0x00B03BF8, compared at 0x006AC892: `|Elevation| > 60`), and a stand point
/// that steep does not fit (`MeleeRing::PointFits`, the same double compared at 0x007CB13F).
const SLOPE_DEGREES: f32 = 60.0;

/// The near-only marks of one ring (`RefreshMeleeRing` `0x006AC510`, after the disabled arc `0x007CB240`): where the whole ring
/// is clear (`0x00A46FC0` with the ring's stored radius, flags 0 and 0) every mark goes (`MeleeRing::ClearNearOnly`
/// `0x007CB1A0`); else each place the arc leaves open is near-only exactly when a wall cell's middle lies in its triangle
/// (`0x00A471E0` over the centre and the place's two vertices, centre + (sin 9i, cos 9i) * radius), a disabled place keeping
/// its old mark. Then, either way, the slope pass (0x006AC7C7-0x006AC8BD): each place neither disabled (+8, 0x006AC7DC) nor
/// near-only (+9, 0x006AC7F8) takes its middle (`MeleeRing::PlaceMiddle` 0x007CB620, halfway between its two vertices) at
/// the walk grid's cell height there (0x006AC846, [`RingWalls::cell_height`]) and is near-only when that point is more than
/// 60 degrees above or below the ring's centre (0x006AC880 `Vector3::Elevation` of the normalised difference, 0x006AC89D; the mark 0x006AC8B2).
fn mark_near(ring: &mut Ring, g: &Geom, face: f32, walls: &RingWalls<'_>) {
    let centre = g.centre.xy();
    let disabled = disabled_places(&g.data, face);
    let vertex = |i: usize| centre + vertex_direction(i as f32 * STEP) * g.radius;
    if (walls.ring_clear)(centre, g.radius) {
        ring.near = [false; PLACES];
    } else {
        for (p, closed) in disabled.iter().enumerate() {
            if !closed {
                ring.near[p] = !(walls.wedge_clear)([centre, vertex(p), vertex((p + 1) % PLACES)]);
            }
        }
    }
    for (p, closed) in disabled.iter().enumerate() {
        if *closed || ring.near[p] {
            continue;
        }
        let middle = place_middle(g.centre, g.radius, p);
        let z = (walls.cell_height)(middle.xy());
        let Vec3 { x: cx, y: cy, z: cz } = g.centre;
        // `Vector3::Elevation` (0x004EE5A0) of the direction as `Vector3::Normalized` gives it (0x00451A30).
        let d = Vec3::new(middle.x - cx, middle.y - cy, z - cz);
        if d.normalized().elevation().abs() > SLOPE_DEGREES {
            ring.near[p] = true;
        }
    }
}

/// RefreshMeleeRing (`CCCreature::RefreshMeleeRing` `0x006AC510`, every frame from CCCreature::Update) for every ring of a
/// target that has a claimant (or is UpdateAlways): first the near-only places ([`mark_near`], the walls `walls` gives), then
/// the bodies (`MeleeRing::MarkPerceivedBody` `0x007CC870`), rebuilt from the creatures its owner perceives (every id
/// of its set that is a creature, up to the owner's own), each on the places [`body_places`] gives, a place keeping the nearer, claims and margins on the places covered
/// gone, and the guard marks (+0x14) two places beyond each end (`0x007CB920`). A ring with no claimant is emptied, its
/// near-only marks too (`MeleeRing::Clear` `0x007CBDD0`), so a first claim sees none. A target's rings are dropped here once a refresh finds no
/// claimant and no UpdateAlways ring (see [`Rings`]).
///
/// The refresh is the owner's own: `CCCreature::Update` runs it over its rings (0x006BE83B, the loop on +0xB48..+0xB4C) in
/// the statue block, so an owner whose update does not run this frame (its turn in the time slice, `World_Update`
/// 0x0064B010; a statue, a non-combatant, one in no AI level list) keeps its rings as they were. One owner, at its turn in
/// the world pass: the bodies are where the updates before it this frame left them.
pub fn refresh_melee_ring(f: &mut Functions<'_>, owner: u32, walls: Walls<'_>) {
    // The centres are made again here only for a creature whose visible byte (+0x1AC) is clear (0x006AC51F `CMP byte
    // [EBX+0x1AC], 0`, 0x006AC52C `JNZ`): a shown one's are the client update's (CALL 0x006BD5F4), made before the updates.
    if f.world.get(owner).is_some_and(|o| !o.scene.shown()) {
        update_melee_ring_centre(f.world, owner); // CALL 0x006AC54C
    }
    let geoms = ring_geoms(f, owner);
    // `RefreshMeleeRing` (0x006AC510) walks every creature's rings (+0xB48), an UpdateAlways one (0x006AC583) refreshed with no
    // claimant; the rings of a target nobody has claimed are not kept otherwise.
    if let std::collections::hash_map::Entry::Vacant(e) = f.world.melee.by_target.entry(owner) {
        if !geoms.iter().any(|g| g.data.always) {
            return;
        }
        e.insert(vec![Ring::default(); geoms.len()]);
    }
    let face = f.world.get(owner).map_or(0.0, ring_facing);
    let area = f.world.get(owner).map(|o| o.area);
    let World { melee, walk_grids, .. } = &mut *f.world;
    // The owner's area's grid (`AreaGridMap::Find` 0x00A486A0 in 0x00A46FC0, 0x00A471E0 and 0x00A473A0), as it stands now.
    let grid = area.and_then(|a| walk_grids.get(a));
    let ring_clear = |c: Vec2, r: f32| grid.is_some_and(|g| g.is_free_with(c, r, false, false));
    let wedge_clear = |t: [Vec2; 3]| grid.is_some_and(|g| g.triangle_clear(t));
    let cell_height = |at: Vec2| grid.map_or(0.0, |g| g.cell_height(at));
    let on_grid = RingWalls {
        ring_clear: &ring_clear,
        wedge_clear: &wedge_clear,
        cell_height: &cell_height,
    };
    let walls = match walls {
        Walls::WalkGrid => &on_grid,
        Walls::Given(walls) => walls,
    };
    // The near-only marks come before the bodies, whose runs stop at them (0x007CC730).
    if let Some(rings) = melee.by_target.get_mut(&owner) {
        for (i, ring) in rings.iter_mut().enumerate() {
            match geoms.get(i) {
                Some(g) if !ring.empty() || g.data.always => {
                    ring.always = g.data.always;
                    mark_near(ring, g, face, walls);
                }
                _ => ring.near = [false; PLACES],
            }
        }
    }
    // The bodies: the owner's perceived set (+0xC18, a `std::set`) walked in ascending id (0x006AC8F8 the first, 0x006AC971
    // the next), each id that resolves to a creature
    // (0x006AC91E, `GetCreatureById`) marked with its place and PersonalSpace (slot 0x9C). The order is seen: a body marked
    // earlier keeps a place against a later one at the same distance, and keeps a guard mark the later one would have made.
    let mut perceived = f
        .world
        .get(owner)
        .map_or_else(Vec::new, |o| o.creature.perception.perceived().collect::<Vec<_>>());
    perceived.sort_unstable();
    // The walk stops at the owner's own id (0x006AC908 `CMP ESI, EAX; JZ` out of the loop): an id after it is not marked.
    let bodies: Vec<(u32, Vec3, f32)> = perceived
        .into_iter()
        .take_while(|&who| who != owner)
        .filter_map(|who| {
            let o = f
                .world
                .get(who)
                .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)?;
            Some((who, o.position, ring_data(f, who).space))
        })
        .collect();
    let Some(rings) = f.world.melee.by_target.get_mut(&owner) else {
        return;
    };
    let mut in_use = false;
    for (i, ring) in rings.iter_mut().enumerate() {
        // A ring with no claimant (0x006AC579) that is not UpdateAlways (0x006AC583) is emptied (`MeleeRing::Clear`
        // 0x007CBDD0), bodies and all.
        let Some(g) = geoms.get(i).filter(|g| !ring.empty() || g.data.always) else {
            ring.clear();
            continue;
        };
        in_use = true;
        for &(who, at, space) in &bodies {
            ring.mark_perceived_body(g, who, at, space);
        }
    }
    // Every ring emptied: the owner's rings are as `BuildPlaces` made them, which Paragon keeps as no entry at all.
    if !in_use {
        f.world.melee.by_target.remove(&owner);
    }
}

/// `MeleeRings::ClearBody` (0x007CBC50): `who` taken off every ring of `owner` ([`Ring::clear_body`]), as `UpdatePerception`
/// (0x006B89B0) does for each creature it loses: until then a body keeps the places it was last marked on.
pub(crate) fn clear_body(world: &mut World, owner: u32, who: u32) {
    if let Some(rings) = world.melee.by_target.get_mut(&owner) {
        for ring in rings {
            ring.clear_body(who);
        }
    }
}

/// Whether a place of a ring fits on the walk grid, and the height there: its circle of `space` free (the circle test
/// 0x00A46FC0 from `MeleeRing::StandPoint` 0x007CBA90), the height the cell's. None where the area has no walk grid: the
/// circle test answers 0 for an area with none (0x00A46FE0).
pub fn ring_fits(grid: Option<&crate::ai::pathfinding::grid::WalkGrid>, at: Vec2, space: f32) -> Option<f32> {
    let g = grid?;
    g.is_free_with(at, space, true, false).then(|| g.cell_height(at))
}

/// `CCCreature::MeleeRingSpot`'s (0x006A8EE0) way with the walk grid: `claim` run with the attacker's own creature stamp
/// lifted from its area's grid where it has one (0x006A8F25, `MovementPath::LiftObstacle` 0x00A627D0 at 0x006A8F30) and put
/// back after it (0x006A8F7D, `PlaceObstacle` 0x006A3BC0), so the attacker's own body does not make the places about it
/// unfit; as it is where the area has no grid.
pub fn with_own_stamp_lifted<T>(
    f: &mut Functions<'_>,
    attacker: u32,
    claim: impl FnOnce(&mut Functions<'_>) -> T,
) -> T {
    let lifted = f.world.walk_grid_of_mut(attacker).and_then(|g| {
        let stamp = g.creature_stamp(attacker).copied()?;
        g.lift_creature(attacker);
        Some(stamp)
    });
    let out = claim(f);
    if let Some(stamp) = lifted
        && let Some(g) = f.world.walk_grid_of_mut(attacker)
    {
        g.place_creature(attacker, stamp);
    }
    out
}

/// The attacker's place on the target's melee ring, asked and claimed (`MeleeRingSpot` 0x006A8EE0, its own stamp lifted),
/// each place fitted to its area's walk grid with the attacker's own personal space: the space the melee approach hands the
/// query (its float 3, read at 0x007AA5FD) is never read. None where the ring has no room.
pub fn melee_place(f: &mut Functions<'_>, attacker: u32, target: u32) -> Option<Vec2> {
    with_own_stamp_lifted(f, attacker, |f| {
        melee_ring_place(f, attacker, target, true, RingFit::WalkGrid).map(Vec3::xy)
    })
}

/// [`refresh_rings`] for every owner, by id: what a test of the rings runs in place of the whole loop
/// ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn refresh_bodies(f: &mut Functions<'_>, walls: &RingWalls<'_>) {
    let mut owners: Vec<u32> = f.world.melee.by_target.keys().copied().collect();
    owners.sort_unstable();
    for owner in owners {
        if crate::frame::turn_of(f.world, owner).is_some_and(|t| t.statue_block) {
            refresh_melee_ring(f, owner, Walls::Given(walls));
        }
    }
}

/// How long an approach may stand before it fails, in ms (`0x00C0F6C8`), doubled unless the creature's
/// combat data and its byte +0xCFC are both set (`quick`).
const STALL_MS: f32 = 1000.0;
/// An update at least this long does not add to the count (300 ms).
const STALL_UPDATE_MS: f32 = 300.0;
/// An update whose own step is this far squared (0.0004, 2 cm) or more starts the count again (`0x007A9130`).
const STALL_STEP_SQUARED: f32 = 0.0004;

/// The approach's standing counter (the sub-action's integer 1 and flag 8; `0x007A9130`, DAOLib
/// dev/TURN_BASED.md). Each update compares the place the controller gave it with the place the update before gave
/// (vector 2, set after every walk part, 0x007A9530): a step of 2 cm or more (`DistanceSquaredXY` 0.0004) arms the count
/// (flag 8) and zeroes it; a shorter one, with the count armed and the creature's AI level (`[+0x2B0]`) above 1, adds the
/// creature's own milliseconds if the update was under 300 ms, and past 1,000 ms times 1 (the combat data's first dword,
/// `[creature+0xC60]`, and the byte +0xCFC, `CCCreature::UpdateByte0xCFC` 0x006A42E0, both non-zero: `quick`, the host's
/// `fighting`) or times 2 (0x007A9812-0x007A9830) it fails the command with -4. There is no memory of where the walker last
/// moved: each update's own step is the test, so a walker pinned in place with a jitter under 2 cm a step stands, and one
/// that creeps over 2 cm a step does not. A search made with the goal chosen (flag 3), not a re-path (state 2), zeroes the
/// count and arms it (`restart`, 0x007A9250); a search by the path's end alone (flag 4, or no path yet) does neither.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stall {
    ms: f32,
    armed: bool,
    previous: Option<Vec2>,
}

impl Stall {
    /// The update's search block ran with its goal chosen and not as a re-path: the count starts again, armed
    /// (`int 1 = 0` and `flag 8 = 1`, 0x007A9250).
    pub fn restart(&mut self) {
        self.ms = 0.0;
        self.armed = true;
    }

    /// The search answered 4 (still searching): the update keeps the creature's place as the next walk part's to compare with
    /// (`SetVector(2, position)` at 0x007A9460) and returns before the walk part, counting nothing.
    pub fn placed(&mut self, here: Vec2) {
        self.previous = Some(here);
    }

    /// One walk part of `ms` milliseconds with the controller's place `here`: whether it has stood too long.
    pub fn stood(&mut self, here: Vec2, ms: f32, quick: bool, ai_level: i32) -> bool {
        // No place to compare with (the first update): a step, as vector 2 holds nothing near.
        let step = self.previous.map_or(f32::INFINITY, |p| here.distance_squared(p));
        self.previous = Some(here);
        if step >= STALL_STEP_SQUARED {
            self.armed = true;
            self.ms = 0.0;
            return false;
        }
        // The counter is skipped at AI levels 0 and 1 (0x007A97DA, DAOLib dev/PARTY.md:525): such an approach
        // never fails for standing.
        if self.armed && ai_level > 1 && ms < STALL_UPDATE_MS {
            self.ms += ms;
            return self.ms > STALL_MS * if quick { 1.0 } else { 2.0 };
        }
        false
    }
}

/// `InMeleeReach` (slot 33, `0x006A3D00`): the centres at most both personal spaces and 1.2 m
/// apart, and the attacker `WithinBand` (1.2 m, least 0) of the place in x and y alone.
pub fn in_melee_reach(f: &Functions<'_>, attacker: u32, target: u32, place: Vec2) -> bool {
    let (Some(a), Some(t)) = (f.world.get(attacker), f.world.get(target)) else {
        return false;
    };
    let (a, t) = (a.position, t.position);
    let centres = a.distance(t);
    centres <= crate::game::combat::attack::reach::reach(f, attacker, target)
        && within_band(a.xy(), place, MELEE_REACH, 0.0)
}

/// Lets go of the places whose holders are gone, dead, or no longer attacking (or using an ability
/// at) the creature whose ring it is, and the rings of creatures gone or dead; the host calls it
/// every frame. The exe releases at the command's end, however it ends (`0x00746A65`, `0x006A3610`,
/// `0x007CC060`; its only other caller is the choice's own `0x007CC5E5`); the sweep covers what the host does not end
/// through its own paths. A target's death releases nothing (read): its attackers' commands end through the swing's -7.
/// Only an object gone from the world loses its rings here.
pub fn sweep(world: &mut World) {
    let stale: Vec<(u32, u32)> = world
        .melee
        .by_target
        .iter()
        .flat_map(|(t, r)| r.iter().flat_map(|r| r.claimants.iter()).map(move |(h, _)| (*t, *h)))
        .filter(|(t, h)| {
            !world.get(*h).is_some_and(|o| {
                !world.creature_dead(*h)
                    && o.current
                        .as_ref()
                        .is_some_and(|c| (c.kind == ATTACK || c.kind == USE_ABILITY) && c.objects.first() == Some(t))
            })
        })
        .collect();
    // A command's end lets go of the holder's places on its target's rings only (`CCCreature::ReleaseMeleeRingClaim`
    // 0x006A3610: `MeleeRings::ReleaseClaim` 0x007CC060 on the target's +0xB44).
    for (t, h) in stale {
        world.melee.release(h, Some(t));
    }
    let gone: Vec<u32> = world
        .melee
        .by_target
        .keys()
        .copied()
        .filter(|t| world.get(*t).is_none())
        .collect();
    for t in gone {
        world.melee.by_target.remove(&t);
    }
}

/// `GetCreaturesInMeleeRing` (0x006712f0): the bodies standing on `owner`'s ring `ring` from `start` to `end` degrees **from the
/// owner's facing** (the handler adds the signed angle between the owner's forward vector and +Y to both ends, then asks
/// `MeleeRings::GetBodiesInArc` 0x007CC6E0, which answers nothing for a ring that does not exist). `MeleeRing::GetBodiesInArc`
/// (0x007CC4F0) wraps both ends to [0, 360] (`WrapAngle` 0x007CAD20, closed at 360), takes `ceil(ArcLength / 9)` places (`ArcLength` 0x007CAD50: the
/// end less the start, 360 more where the end is below it, so equal ends are no place) from `floor(start / 9)` (`FloorToPlace`
/// 0x007CAE30, `CeilToPlace` 0x007CAE80, `WrapPlaceIndex` 0x007CAFF0), and lists each place's perceived body (+0x0C, which
/// [`refresh_bodies`] marks), each once. These are the creatures its owner perceives standing there, not those holding a place
/// to attack from (DAOLib dev/TURN_BASED.md, "GetCreaturesInMeleeRing"). The angles run clockwise like the places' bearings. The
/// hostile ones only where asked (`IsObjectHostile`).
pub fn creatures_in_ring(world: &World, owner: u32, start: f32, end: f32, hostile_only: bool, ring: i32) -> Vec<u32> {
    let Ok(ring) = usize::try_from(ring) else {
        return Vec::new();
    };
    // The owner as `GetCreatureById` (0x005D58C0, called at 0x006713D4) answers it: anything not a creature skips the
    // search (`JZ` at 0x006713DD) and the empty list is pushed.
    let Some(o) = world
        .get(owner)
        .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
    else {
        return Vec::new();
    };
    let Some(ring) = world.melee.by_target.get(&owner).and_then(|r| r.get(ring)) else {
        return Vec::new();
    };
    // The signed angle as `SignedAngleBetween` answers it (0x006713F0), from -180 to 180, added to each end as a float
    // (0x00671406, 0x0067141C) before the ring wraps the sums: not [`ring_facing`]'s 0 to 360, which would put a sum the
    // exe has at 0 on the closed range's 360 (an arc from a negative facing's own negation to a turn past it is 0 to
    // 360, the whole ring, not 360 to 360, nobody).
    let face = o.orientation.signed_angle_between(Vec3::Y);
    let (start, end) = (wrap_angle(start + face), wrap_angle(end + face));
    let span = arc_length(start, end);
    let first = floor_to_place(start) as usize;
    let count = ceil_to_place(span) as usize;
    let mut found: Vec<u32> = Vec::new();
    for place in first..first + count {
        let body = ring.body[wrap_place_index(place as i32) as usize];
        if body != OBJECT_INVALID && !found.contains(&body) {
            found.push(body);
        }
    }
    if hostile_only {
        found.retain(|&b| hostile_to(world, owner, b));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `PlaceOfPoint` 0x007CAF60: the bearing is `SignedAngleBetween` of the unit difference with +Y, clockwise, wrapped by
    /// 360; a point on the centre is (1, 0, 0) by `Vector3::Normalized`, a bearing of 90.
    #[test]
    fn a_bearing_is_the_signed_angle_from_plus_y_and_a_point_on_the_centre_is_due_east() {
        assert_eq!(bearing(0.0, 2.0), 0.0);
        assert!((bearing(3.0, 0.0) - 90.0).abs() < 1e-3);
        assert!((bearing(0.0, -1.0) - 180.0).abs() < 1e-3);
        assert!((bearing(-5.0, 0.0) - 270.0).abs() < 1e-3);
        assert!((bearing(0.0, 0.0) - 90.0).abs() < 1e-3, "no direction is (1, 0, 0)");
    }

    /// `BuildPlaces` 0x007CB400: a vertex is +Y turned by the angle negated, so clockwise; `PlaceDirection` 0x007CB6B0 is
    /// the unit direction of the middle of a place's two vertices.
    #[test]
    fn a_rings_vertices_run_clockwise_from_plus_y() {
        let near = |a: Vec2, b: Vec2| (a - b).length() < 1e-5;
        assert!(near(vertex_direction(0.0), Vec2::Y));
        assert!(near(vertex_direction(90.0), Vec2::X));
        assert!(near(vertex_direction(180.0), -Vec2::Y));
        let middle = place_direction(Vec3::ZERO, 2.0, 0);
        let half = (STEP / 2.0).to_radians();
        assert!(near(middle, Vec2::new(half.sin(), half.cos())), "{middle:?}");
        assert!((middle.length() - 1.0).abs() < 1e-6, "unit, not the chord's middle");
    }

    /// `MeleeRing::ClampRadius` 0x007CACE0: a radius below the float at 0x00B23120 is stored as it (0x007CACF0).
    #[test]
    fn clamp_radius_raises_a_radius_below_the_least_to_it() {
        assert_eq!(clamp_radius(0.0), MIN_RADIUS);
        assert_eq!(clamp_radius(-2.5), MIN_RADIUS);
        assert_eq!(clamp_radius(5e-7), MIN_RADIUS);
        assert_eq!(clamp_radius(f32::NEG_INFINITY), MIN_RADIUS);
    }

    /// 0x007CACEE: FCOM sets C3 on equality, so the store is skipped.
    #[test]
    fn clamp_radius_keeps_a_radius_equal_to_the_least() {
        assert_eq!(clamp_radius(MIN_RADIUS).to_bits(), MIN_RADIUS.to_bits());
    }

    /// 0x007CACEE: FCOM sets C0 when the radius is above the least, so the store is skipped.
    #[test]
    fn clamp_radius_keeps_a_radius_above_the_least() {
        assert_eq!(clamp_radius(2e-6), 2e-6);
        assert_eq!(clamp_radius(1.55), 1.55);
        assert_eq!(clamp_radius(f32::INFINITY), f32::INFINITY);
    }

    /// 0x007CACEB: an unordered FCOM sets C0, C2 and C3, so `TEST AH, 0x41` jumps past the store and NaN stays NaN.
    #[test]
    fn clamp_radius_keeps_a_nan_radius() {
        assert!(clamp_radius(f32::NAN).is_nan());
    }

    /// `BuildPlaces` 0x007CB400 clamps (0x007CB40E) before it adds the 0.1 (0x007CB418): a space that leaves the radius
    /// below the least gives the least plus 0.1, not 0.1 alone, and a space that leaves it above is not clamped.
    #[test]
    fn ring_radius_clamps_before_the_tenth_is_added() {
        assert_eq!(ring_radius(-MELEE_REACH), MIN_RADIUS + RADIUS_PAD);
        assert_eq!(ring_radius(-MELEE_REACH - 1.0), MIN_RADIUS + RADIUS_PAD);
        assert!(
            ring_radius(-MELEE_REACH) > RADIUS_PAD,
            "the least is under the 0.1, not lost"
        );
        assert!(ring_radius(f32::NAN).is_nan());
        assert_eq!(
            ring_radius(0.35),
            0.35 + MELEE_REACH + RADIUS_PAD,
            "above the least: not clamped"
        );
    }

    /// `BuildPlaces` 0x007CB41B adds the double at 0x00AE7D70, 0.10000000149011612: the float 0.1 widened. The caller's radius
    /// is a float (space + 1.2, `CreateMeleeRings` 0x006AC3B6..0x006AC3C1) and the sum is stored as a float (0x007CB424), so the
    /// stored radius is the float sum of the two, bit for bit, not the radius plus the difference of 1.3 and 1.2.
    #[test]
    fn ring_radius_adds_the_float_tenth_bit_for_bit() {
        assert_eq!(f64::from(RADIUS_PAD), 0.100_000_001_490_116_12);
        for space in [0.35_f32, 0.5, 1.0, 2.75] {
            let exe = (f64::from(space + MELEE_REACH) + 0.100_000_001_490_116_12_f64) as f32;
            assert_eq!(ring_radius(space).to_bits(), exe.to_bits(), "space {space}");
        }
    }

    /// `BuildPlaces` 0x007CB427..0x007CB451: the step (+0x14) is 360 over the count, the 40 of 0x00B230F8[0], so 9 degrees.
    #[test]
    fn build_places_step_is_a_full_turn_over_the_forty_places() {
        assert_eq!(PLACES, 40);
        assert_eq!(360.0 / PLACES as f32, STEP);
        assert_eq!(STEP, 9.0);
    }

    /// `BuildPlaces` 0x007CB581..0x007CB586 and 0x007CB5D9..0x007CB5DD: place i runs from vertex i to vertex i + 1, and the
    /// last from vertex 39 back to vertex 0; each vertex the radius out at 9i degrees clockwise from +Y. A place's middle
    /// (`PlaceMiddle` 0x007CB620) is half way between its two.
    #[test]
    fn build_places_place_runs_from_its_vertex_to_the_next_and_the_last_to_vertex_zero() {
        let radius = ring_radius(0.5);
        let vertex = |i: usize| {
            let a = (i as f32 * 9.0).to_radians();
            Vec2::new(a.sin(), a.cos()) * radius
        };
        for p in 0..40 {
            let next = if p == 39 { 0 } else { p + 1 };
            let middle = (vertex(p) + vertex(next)) * 0.5;
            let got = place_middle(Vec3::ZERO, radius, p);
            assert!((got.xy() - middle).length() < 1e-4, "place {p}: {got:?}");
            assert_eq!(got.z, 0.0);
        }
    }

    /// `BuildPlaces` 0x007CB572..0x007CB597, 0x007CB5CA..0x007CB5F2: every place starts with no body (distance 65505.0, the float
    /// at 0x00B07ECC; body -1), no guard, claim or margin (-1), and neither disabled nor near-only. The old places are discarded
    /// first (0x007CB550), so a ring built after another was marked holds none of its marks.
    #[test]
    fn build_places_every_place_starts_empty() {
        let mut old = Ring::default();
        old.mark_body(3, 7, 1.0);
        old.near[4] = true;
        old.claim[5] = 7;
        let ring = Ring::default();
        assert!(ring.empty());
        assert_eq!(NO_BODY, 65505.0);
        assert_eq!(NO_BODY.to_bits(), 0x477F_E100);
        for p in 0..PLACES {
            assert_eq!(ring.body[p], OBJECT_INVALID);
            assert_eq!(ring.body_distance[p], NO_BODY);
            assert_eq!(ring.guard[p], OBJECT_INVALID);
            assert_eq!(ring.claim[p], OBJECT_INVALID);
            assert_eq!(ring.margin[p], OBJECT_INVALID);
            assert!(!ring.near[p]);
        }
        assert_eq!(OBJECT_INVALID, u32::MAX, "the exe's -1");
        assert!(
            closed(disabled_places(&arc(0.0, 0.0), 0.0)).is_empty(),
            "no place disabled with no arc"
        );
    }

    /// `BuildPlaces` 0x007CB4A0..0x007CB504: vertex i is +Y turned by -9i degrees, scaled by the stored radius: vertex 10 is
    /// on +X and vertex 30 on -X, each at the radius.
    #[test]
    fn build_places_vertices_lie_on_the_radius_clockwise() {
        let radius = ring_radius(0.5);
        let near = |a: Vec2, b: Vec2| (a - b).length() < 1e-5;
        assert!(near(vertex_direction(0.0) * radius, Vec2::Y * radius));
        assert!(near(vertex_direction(10.0 * STEP) * radius, Vec2::X * radius));
        assert!(near(vertex_direction(30.0 * STEP) * radius, -Vec2::X * radius));
        for i in 0..PLACES {
            let v = vertex_direction(i as f32 * STEP) * radius;
            assert!((v.length() - radius).abs() < 1e-5, "vertex {i}");
        }
    }

    /// The point at `degrees` clockwise from +Y, half way out on a ring of radius 10 about the origin.
    fn at_bearing(degrees: f32) -> Vec2 {
        let a = degrees.to_radians();
        Vec2::new(a.sin(), a.cos()) * 5.0
    }

    /// `MeleeRing::ValidateCountIndex` 0x007CAD00 stores 0 over a negative index (0x007CAD05, 0x007CAD0C), so the count
    /// `BuildPlaces` reads (0x007CB427) is always the 40 of 0x00B230F8[0]: a run as wide as the ring is place 0 and its 39 others,
    /// whatever the radius.
    #[test]
    fn a_ring_always_has_the_tables_first_count_of_places() {
        for radius in [0.5, 1.55, 10.0] {
            assert_eq!(
                width_in_places(Vec3::ZERO, radius, 1000.0),
                2 * PLACES as u32 - 1,
                "radius {radius}"
            );
        }
    }

    /// An index of 1 or more is stored over with 0 (0x007CAD07..0x007CAD0C), so no later entry of 0x00B230F8 is used: the
    /// 40 places close the ring, place 39 ending at 360 degrees where place 0 begins.
    #[test]
    fn a_rings_forty_places_close_the_circle() {
        assert_eq!(PLACES as f32 * STEP, 360.0);
        let last = at_bearing(355.5);
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, PLACES - 1, last, 0.001));
        assert!(!place_covered_by_circle(Vec2::ZERO, 10.0, PLACES - 2, last, 0.001));
        assert!(!place_covered_by_circle(Vec2::ZERO, 10.0, 0, last, 0.001));
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, 0, at_bearing(4.5), 0.001));
    }

    /// An index of 0 is kept (0x007CAD0A), so the places are 40 of 9 degrees: place 10 spans 90 to 99 degrees clockwise from +Y.
    #[test]
    fn a_rings_places_are_nine_degrees_each() {
        let inside = at_bearing(94.5);
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, 10, inside, 0.001));
        assert!(!place_covered_by_circle(Vec2::ZERO, 10.0, 9, inside, 0.001));
        assert!(!place_covered_by_circle(Vec2::ZERO, 10.0, 11, inside, 0.001));
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, 9, at_bearing(85.5), 0.001));
    }

    /// `PlaceCoveredByCircle` (0x007CB790, `PointInTriangle` CALL 0x007CB84E): a circle of no width whose centre lies inside the
    /// triangle of the ring's centre and place 0's two vertices reaches no edge, and still covers the place.
    #[test]
    fn place_covered_by_circle_a_point_inside_the_triangle_needs_no_width() {
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, 0, at_bearing(4.5), 0.0));
        assert!(!place_covered_by_circle(Vec2::ZERO, 10.0, 1, at_bearing(4.5), 0.0));
    }

    /// The triangle of the `PointInTriangle` (0x004EB070) tests, wound so every cross is positive inside.
    const TRI: [Vec2; 3] = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, 0.0)];

    /// 0x004EB0F7: a point strictly inside, every cross above 0, is in.
    #[test]
    fn point_in_triangle_a_point_inside_is_in() {
        let [a, b, c] = TRI;
        assert!(point_in_triangle(Vec2::new(0.25, 0.25), a, b, c));
        assert!(point_in_triangle(Vec2::new(0.1, 0.8), a, b, c));
    }

    /// 0x004EB0A3: the other winding turns every cross's sign, so the first test fails and no inside point is in.
    #[test]
    fn point_in_triangle_the_other_winding_holds_nothing() {
        let [a, b, c] = TRI;
        assert!(!point_in_triangle(Vec2::new(0.25, 0.25), a, c, b));
        assert!(!point_in_triangle(Vec2::new(0.1, 0.8), a, c, b));
    }

    /// Each test fails alone: past edge a-b (0x004EB0A3), past b-c (0x004EB0D1), past c-a (0x004EB0F4), each point inside
    /// the other two edges.
    #[test]
    fn point_in_triangle_outside_any_one_edge_is_out() {
        let [a, b, c] = TRI;
        for p in [Vec2::new(-0.1, 0.5), Vec2::new(0.6, 0.6), Vec2::new(0.5, -0.1)] {
            assert!(!point_in_triangle(p, a, b, c), "{p:?}");
        }
    }

    /// A cross of exactly 0 passes (0x004EB0A0 `TEST AH, 0x41` takes equal; the `JNP`s at 0x004EB0D1 and 0x004EB0F4 fall
    /// through): a point on each edge, and each vertex, is in.
    #[test]
    fn point_in_triangle_the_edges_and_vertices_are_in() {
        let [a, b, c] = TRI;
        for p in [Vec2::new(0.0, 0.5), Vec2::new(0.5, 0.5), Vec2::new(0.5, 0.0), a, b, c] {
            assert!(point_in_triangle(p, a, b, c), "{p:?}");
        }
    }

    /// Only x and y are read (offsets 0 and 4): points that differ in z alone, taken to the ground, answer alike.
    #[test]
    fn point_in_triangle_reads_x_and_y_alone() {
        let [a, b, c] = TRI;
        let ground = |v: Vec3| Vec2::new(v.x, v.y);
        for z in [-5.0, 0.0, 7.5] {
            assert!(point_in_triangle(ground(Vec3::new(0.25, 0.25, z)), a, b, c));
            assert!(!point_in_triangle(ground(Vec3::new(0.6, 0.6, z)), a, b, c));
        }
    }

    /// An unordered compare passes each test (C3|C2|C0 takes 0x004EB0A3's `JNZ` and leaves both `JNP`s' parity even): a NaN
    /// point is in, and a NaN vertex leaves only its finite cross to decide.
    #[test]
    fn point_in_triangle_a_nan_cross_passes() {
        let [a, b, c] = TRI;
        assert!(point_in_triangle(Vec2::new(f32::NAN, 0.25), a, b, c));
        assert!(point_in_triangle(Vec2::new(f32::NAN, f32::NAN), a, c, b));
        let a_nan = Vec2::new(f32::NAN, 0.0);
        // Crosses 1 and 3 read a.x: NaN. Cross 2 (b-c) decides.
        assert!(point_in_triangle(Vec2::new(0.25, 0.25), a_nan, b, c));
        assert!(!point_in_triangle(Vec2::new(0.6, 0.6), a_nan, b, c));
    }

    /// 0x007CB7F4, 0x007CB81C, 0x007CB836: each of the triangle's three edges on its own lets an outside circle cover place 0
    /// (vertices at bearings 0 and 9, radius 10): the spoke to vertex 0 (x = 0), the chord on the radius, and the spoke back
    /// from vertex 1. Each point is 1 from its edge alone and more than 1.5 from the other two.
    #[test]
    fn place_covered_by_circle_any_one_edge_in_reach_covers() {
        let (s, c) = 9f32.to_radians().sin_cos();
        let by_spoke_0 = Vec2::new(-1.0, 5.0);
        let by_chord = at_bearing(4.5) * (11.0 / 5.0);
        let by_spoke_1 = Vec2::new(5.0 * s + c, 5.0 * c - s);
        for p in [by_spoke_0, by_chord, by_spoke_1] {
            assert!(!point_in_triangle(
                p,
                Vec2::ZERO,
                vertex_direction(0.0) * 10.0,
                vertex_direction(STEP) * 10.0
            ));
            assert!(place_covered_by_circle(Vec2::ZERO, 10.0, 0, p, 1.1), "{p:?}");
            assert!(!place_covered_by_circle(Vec2::ZERO, 10.0, 0, p, 0.8), "{p:?}");
        }
    }

    /// `SegmentMeetsCircle` (0x004EB240, 0x004EB2C1 and 0x004EB2D4): an end of an edge meets the circle only strictly inside
    /// it. A point 1 below the ring's centre, where no edge's foot falls on its segment, is exactly 1 from the centre: a width
    /// of 1 does not cover place 0, one just over does.
    #[test]
    fn place_covered_by_circle_an_end_must_be_strictly_inside() {
        let below = Vec2::new(0.0, -1.0);
        assert!(!place_covered_by_circle(Vec2::ZERO, 10.0, 0, below, 1.0));
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, 0, below, 1.0001));
    }

    /// `FootOnSegment` (0x004EAF10) then `FCOMP` 0x004EB30A with `TEST AH, 0x41` / `JNP`: the foot on an edge counts at a
    /// distance of exactly the width. (-1, 5) has its foot (0, 5) on the spoke to vertex 0, exactly 1 away.
    #[test]
    fn place_covered_by_circle_the_foot_at_exactly_the_width_counts() {
        let p = Vec2::new(-1.0, 5.0);
        assert_eq!(vertex_direction(0.0) * 10.0, Vec2::new(0.0, 10.0));
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, 0, p, 1.0));
        assert!(!place_covered_by_circle(Vec2::ZERO, 10.0, 0, p, 0.999));
    }

    /// The false return through 0x007CB84E: an outside circle that reaches none of the edges does not cover the place, however
    /// near the place it lies.
    #[test]
    fn place_covered_by_circle_no_edge_and_outside_is_not_covered() {
        for p in [Vec2::new(-3.0, 5.0), at_bearing(4.5) * 3.0, Vec2::new(0.0, -2.0)] {
            assert!(!place_covered_by_circle(Vec2::ZERO, 10.0, 0, p, 1.0), "{p:?}");
        }
    }

    /// 0x007CB79E and 0x007CB7C1: a place's vertices come from the ring's list (`BuildPlaces` 0x007CB400), place p spanning
    /// vertices p and p + 1 and place 39 ending on vertex 0, at bearing 0. A circle of no width on a vertex is in the triangle
    /// (`PointInTriangle` 0x004EB070 holds the edges), so vertex 0 is covered by places 39 and 0 both, vertex 39 by 38 and 39.
    #[test]
    fn place_covered_by_circle_the_last_place_ends_on_vertex_0() {
        let v0 = vertex_direction(0.0) * 10.0;
        let v39 = vertex_direction((PLACES - 1) as f32 * STEP) * 10.0;
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, PLACES - 1, v0, 0.0));
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, 0, v0, 0.0));
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, PLACES - 1, v39, 0.0));
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, PLACES - 2, v39, 0.0));
        assert!(!place_covered_by_circle(Vec2::ZERO, 10.0, 1, v0, 0.0));
    }

    /// `Math::Vector4f::Add` (0x00A38A20): the vertices are the ring's centre plus the radius along each direction, so the
    /// answers move with the ring.
    #[test]
    fn place_covered_by_circle_moves_with_the_ring() {
        let cases = [
            (at_bearing(4.5), 0.0, true),
            (Vec2::new(-1.0, 5.0), 1.1, true),
            (Vec2::new(-1.0, 5.0), 0.8, false),
            (at_bearing(4.5) * 3.0, 1.0, false),
        ];
        for centre in [Vec2::ZERO, Vec2::new(100.0, -50.0), Vec2::new(-7.5, 3.25)] {
            for (p, width, covered) in cases {
                assert_eq!(
                    place_covered_by_circle(centre, 10.0, 0, centre + p, width),
                    covered,
                    "{centre:?} {p:?}"
                );
            }
        }
    }

    /// The places of `ring` whose margin is `who`.
    fn margin_of(ring: &Ring, who: u32) -> Vec<usize> {
        (0..PLACES).filter(|&p| ring.margin[p] == who).collect()
    }

    /// `MarkClaimMargin` (0x007CB870) as `Claim` (0x007CC4B5 to 0x007CC4C6) calls it for the run 8 to 12 (c 10, m 2): from
    /// 7 downward and from 13 upward, each loop 0 to `s_claimMarginPlaces` (1) inclusive, so 6, 7, 13 and 14 and no other.
    #[test]
    fn mark_claim_margin_marks_two_places_beyond_each_end() {
        let mut ring = Ring::default();
        ring.mark_claim_margin(7, 13, 5);
        assert_eq!(margin_of(&ring, 5), [6, 7, 13, 14]);
        assert_eq!(margin_of(&ring, OBJECT_INVALID).len(), PLACES - 2 * MARGIN as usize);
    }

    /// 0x007CB89C and 0x007CB8EF: the id goes only where the margin is -1; a place another holds keeps its holder.
    #[test]
    fn mark_claim_margin_keeps_another_ids_margin() {
        let mut ring = Ring::default();
        ring.margin[7] = 3;
        ring.margin[14] = 3;
        ring.mark_claim_margin(7, 13, 5);
        assert_eq!(margin_of(&ring, 5), [6, 13]);
        assert_eq!(margin_of(&ring, 3), [7, 14]);
    }

    /// `WrapPlaceIndex` (0x007CAFF0, CALL 0x007CB883 and 0x007CB8D6): below 0 is 39 and past 39 is 0. From 0 downward and from
    /// 39 upward the two sides land on 0 and 39 both (each place marked once); from -1 and from 40, a run 0 to 39, on 39, 38,
    /// 0 and 1.
    #[test]
    fn mark_claim_margin_wraps_round_the_ring() {
        let mut ring = Ring::default();
        ring.mark_claim_margin(0, PLACES as i32 - 1, 5);
        assert_eq!(margin_of(&ring, 5), [0, PLACES - 1]);
        let mut ring = Ring::default();
        ring.mark_claim_margin(-1, PLACES as i32, 5);
        assert_eq!(margin_of(&ring, 5), [0, 1, PLACES - 2, PLACES - 1]);
    }

    /// The only stores are at 0x007CB8B6 and 0x007CB909, to +0x1C: the places' claims, guard marks and bodies stay.
    #[test]
    fn mark_claim_margin_writes_the_margin_alone() {
        let mut ring = Ring::default();
        for p in [6, 7, 13, 14] {
            ring.claim[p] = 2;
            ring.guard[p] = 3;
            ring.body[p] = 4;
        }
        ring.mark_claim_margin(7, 13, 5);
        assert_eq!(margin_of(&ring, 5), [6, 7, 13, 14]);
        for p in [6, 7, 13, 14] {
            assert_eq!((ring.claim[p], ring.guard[p], ring.body[p]), (2, 3, 4), "place {p}");
        }
        assert!(ring.claim.iter().filter(|&&h| h != OBJECT_INVALID).count() == 4);
        assert!(ring.body_distance.iter().all(|&d| d == NO_BODY));
    }

    /// The places of `ring` whose guard mark is `who`.
    fn guard_of(ring: &Ring, who: u32) -> Vec<usize> {
        (0..PLACES).filter(|&p| ring.guard[p] == who).collect()
    }

    /// `MarkMargin` (0x007CB920) as `MarkPerceivedBody` (0x007CCA9D to 0x007CCAB3) calls it for a body over 5 places about
    /// place 20 (h = (5 - 1) >> 1 = 2): from 17 downward and from 23 upward, so 16, 17, 23 and 24 and no other.
    #[test]
    fn mark_margin_guards_two_places_beyond_the_span() {
        let mut ring = Ring::default();
        let (p, h) = (20, (5 - 1) >> 1);
        ring.mark_margin(p - h - 1, p + h + 1, 6);
        assert_eq!(guard_of(&ring, 6), [16, 17, 23, 24]);
        assert_eq!(guard_of(&ring, OBJECT_INVALID).len(), PLACES - 4);
    }

    /// 0x007CB920 to 0x007CB937: each side takes the larger of the two statics (both 1) plus one, `MARGIN` places, the
    /// count a claim's margin takes too (`MarkClaimMargin` 0x007CB870): the same span gets both on the same places.
    #[test]
    fn mark_margin_takes_as_many_places_as_a_claims_margin() {
        assert_eq!(MARGIN, 2);
        let mut ring = Ring::default();
        ring.mark_margin(9, 15, 6);
        ring.mark_claim_margin(9, 15, 6);
        assert_eq!(guard_of(&ring, 6), margin_of(&ring, 6));
        assert_eq!(guard_of(&ring, 6).len(), 2 * MARGIN as usize);
    }

    /// 0x007CB95C and 0x007CB9AF: the id goes only where the guard is -1; another body's guard mark stays.
    #[test]
    fn mark_margin_keeps_another_bodys_guard() {
        let mut ring = Ring::default();
        ring.guard[16] = 3;
        ring.guard[23] = 3;
        ring.mark_margin(17, 23, 6);
        assert_eq!(guard_of(&ring, 6), [17, 24]);
        assert_eq!(guard_of(&ring, 3), [16, 23]);
    }

    /// `WrapPlaceIndex` (0x007CAFF0, CALL 0x007CB943 and 0x007CB996): from 0 downward is 0 and 39; from 39 upward is 39 and
    /// 0; from -1 and from 40, 39 and 38, 0 and 1.
    #[test]
    fn mark_margin_wraps_round_the_ring() {
        let mut ring = Ring::default();
        ring.mark_margin(0, PLACES as i32 - 1, 6);
        assert_eq!(guard_of(&ring, 6), [0, PLACES - 1]);
        let mut ring = Ring::default();
        ring.mark_margin(-1, PLACES as i32, 6);
        assert_eq!(guard_of(&ring, 6), [0, 1, PLACES - 2, PLACES - 1]);
    }

    /// The only stores are at 0x007CB97A and 0x007CB9CD, to +0x14: claims, margins, bodies and their distances stay.
    #[test]
    fn mark_margin_writes_the_guard_alone() {
        let mut ring = Ring::default();
        for p in [16, 17, 23, 24] {
            ring.claim[p] = 2;
            ring.margin[p] = 3;
            ring.body[p] = 4;
            ring.body_distance[p] = 1.5;
        }
        ring.mark_margin(17, 23, 6);
        assert_eq!(guard_of(&ring, 6), [16, 17, 23, 24]);
        for p in [16, 17, 23, 24] {
            assert_eq!((ring.claim[p], ring.margin[p], ring.body[p]), (2, 3, 4), "place {p}");
            assert_eq!(ring.body_distance[p], 1.5);
        }
        assert_eq!(margin_of(&ring, OBJECT_INVALID).len(), PLACES - 4);
    }

    /// `WidthInPlaces` (0x007CB9E0): 1 for place 0, and 2 (0x007CBA71) for each place from 1 up that the circle about the
    /// ring's point on place 0's middle covers (`PlaceCoveredByCircle` CALL 0x007CBA65). On a ring of radius 3 the near spokes
    /// of places 1, 2 and 3 are 3 sin(9k - 4.5 degrees) from that point, 0.235, 0.70 and 1.15: a width of 1 covers 1 and 2,
    /// not 3, so 5.
    #[test]
    fn width_in_places_counts_two_for_each_covered_place() {
        // Place 0's middle bearing, 4.5 degrees, at the radius 3 (`at_bearing` is at 5).
        let point = at_bearing(4.5) * (3.0 / 5.0);
        assert!(place_covered_by_circle(Vec2::ZERO, 3.0, 1, point, 1.0));
        assert!(place_covered_by_circle(Vec2::ZERO, 3.0, 2, point, 1.0));
        assert!(!place_covered_by_circle(Vec2::ZERO, 3.0, 3, point, 1.0));
        assert_eq!(
            width_in_places(Vec3::ZERO, 3.0, 1.0),
            (RUN_CENTRE + 2 * RUN_PER_COVERED) as u32
        );
    }

    /// 0x007CBA6C: the first place not covered ends the count. Place 39, next to place 0 the other way, is as near as place
    /// 1 (0.235 at radius 3), so a width of 0.24 covers it; but place 2 is not covered and the walk never gets there: 3.
    #[test]
    fn width_in_places_stops_at_the_first_place_not_covered() {
        // Place 0's middle bearing, 4.5 degrees, at the radius 3 (`at_bearing` is at 5).
        let point = at_bearing(4.5) * (3.0 / 5.0);
        assert!(place_covered_by_circle(Vec2::ZERO, 3.0, 1, point, 0.24));
        assert!(!place_covered_by_circle(Vec2::ZERO, 3.0, 2, point, 0.24));
        assert!(place_covered_by_circle(Vec2::ZERO, 3.0, PLACES - 1, point, 0.24));
        assert_eq!(width_in_places(Vec3::ZERO, 3.0, 0.24), 3);
    }

    /// 0x007CBA74: with every place covered the loop ends at the place count, 1 + 2 * 39 = 79. The count is odd whatever the
    /// width, so `Claim`'s (count - 1) >> 1 (0x007CC3A2, 0x007CC475) loses nothing.
    #[test]
    fn width_in_places_is_odd_and_79_with_every_place_covered() {
        assert_eq!(width_in_places(Vec3::ZERO, 3.0, 100.0), 2 * PLACES as u32 - 1);
        for width in [0.0, 0.1, 0.3, 0.8, 1.5, 2.5, 4.0, 7.0, 100.0] {
            let count = width_in_places(Vec3::ZERO, 3.0, width);
            assert_eq!(count % 2, 1, "width {width}");
        }
    }

    /// 0x007CBA2B to 0x007CBA3B: the point is the stored radius along place 0's unit direction, on the ring's circle, not the
    /// middle of place 0's chord, which is nearer the centre by cos 4.5 degrees. On a ring of radius 10 place 1's near spoke
    /// is 10 sin 4.5 = 0.7846 from the point on the circle and 0.7822 from the chord's middle: a width of 0.783 between the
    /// two does not reach place 1, and 0.786 does.
    #[test]
    fn width_in_places_measures_from_the_full_radius_not_the_chords_middle() {
        assert_eq!(width_in_places(Vec3::ZERO, 10.0, 0.783), 1);
        assert_eq!(width_in_places(Vec3::ZERO, 10.0, 0.786), 3);
        // From the chord's middle the narrower width would reach place 1.
        let chord_middle = at_bearing(4.5) * 2.0 * 4.5_f32.to_radians().cos();
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, 1, chord_middle, 0.783));
    }

    /// A wider circle never covers fewer places, and one that reaches no other place leaves place 0's count, 1 (0x007CBA29).
    #[test]
    fn width_in_places_grows_with_the_width_from_1() {
        assert_eq!(width_in_places(Vec3::ZERO, 3.0, 0.0), RUN_CENTRE as u32);
        assert_eq!(width_in_places(Vec3::ZERO, 3.0, 0.2), RUN_CENTRE as u32);
        let mut last = 0;
        for i in 0..=60 {
            let count = width_in_places(Vec3::ZERO, 3.0, i as f32 * 0.1);
            assert!(count >= last, "width {}: {count} after {last}", i as f32 * 0.1);
            last = count;
        }
        assert_eq!(last, 2 * PLACES as u32 - 1);
    }

    /// `ADDPS` 0x007CBA44: the point is the ring's own, the centre added; the triangles are at the centre too. A ring standing
    /// anywhere, raised or not, counts as one at the origin does.
    #[test]
    fn width_in_places_counts_the_same_wherever_the_ring_stands() {
        for width in [0.2, 0.5, 1.0, 2.0, 100.0] {
            let at_origin = width_in_places(Vec3::ZERO, 3.0, width);
            for centre in [Vec3::new(100.0, -50.0, 0.0), Vec3::new(-7.5, 3.25, 12.0)] {
                assert_eq!(
                    width_in_places(centre, 3.0, width),
                    at_origin,
                    "{centre:?} width {width}"
                );
            }
        }
    }

    /// Every compare of `SegmentMeetsCircle` (0x004EB240) is false on unordered, so a NaN width meets no edge; the triangle
    /// takes no width, so a point inside it is still covered.
    #[test]
    fn place_covered_by_circle_a_nan_width_covers_by_the_triangle_alone() {
        assert!(!place_covered_by_circle(
            Vec2::ZERO,
            10.0,
            0,
            Vec2::new(-1.0, 5.0),
            f32::NAN
        ));
        assert!(!place_covered_by_circle(
            Vec2::ZERO,
            10.0,
            0,
            Vec2::new(0.0, -0.5),
            f32::NAN
        ));
        assert!(place_covered_by_circle(Vec2::ZERO, 10.0, 0, at_bearing(4.5), f32::NAN));
    }

    /// `PointInTriangle` (0x004EB070, CALL 0x007CB84E) counts the triangle's edges as inside (a product of exactly 0 passes,
    /// 0x004EB0A3): (0, 5) lies on the spoke to vertex 0, the edge places 39 and 0 share, and both cover it with a circle of
    /// no width, and by the triangle alone where a NaN width lets no edge meet. Place 1 does not hold it.
    #[test]
    fn place_covered_by_circle_a_point_on_an_edge_is_in_the_triangle() {
        let on_spoke = Vec2::new(0.0, 5.0);
        assert_eq!(vertex_direction(0.0) * 10.0, Vec2::new(0.0, 10.0));
        for width in [0.0, f32::NAN] {
            assert!(place_covered_by_circle(Vec2::ZERO, 10.0, 0, on_spoke, width));
            assert!(place_covered_by_circle(Vec2::ZERO, 10.0, PLACES - 1, on_spoke, width));
            assert!(!place_covered_by_circle(Vec2::ZERO, 10.0, 1, on_spoke, f32::NAN));
        }
    }

    /// `BuildPlaces` (0x007CB400) stores each vertex as the ring's radius times its unit direction, and 0x007CB7BC and
    /// 0x007CB7DE add the centre: a point 15 out at place 0's middle bearing is inside the triangle of a ring of radius 20
    /// and beyond the chord of one of radius 10, where a circle of no width reaches nothing.
    #[test]
    fn place_covered_by_circle_the_triangle_reaches_as_far_as_the_radius() {
        let out = at_bearing(4.5) * 3.0;
        assert!(place_covered_by_circle(Vec2::ZERO, 20.0, 0, out, 0.0));
        assert!(!place_covered_by_circle(Vec2::ZERO, 10.0, 0, out, 0.0));
        let centre = Vec2::new(100.0, -50.0);
        assert!(place_covered_by_circle(centre, 20.0, 0, centre + out, 0.0));
        assert!(!place_covered_by_circle(centre, 10.0, 0, centre + out, 0.0));
    }
    use crate::game::commands::CommandData;
    use crate::world::state::object::ObjectType;

    /// `WrapAngle` (0x007CAD20) over `Angle::Wrap(v, 0, 360)`: an angle inside the closed range, both ends included, is
    /// kept to the bit (0x004EDD8B skips the adds, 0x004EDDBB the subtractions).
    #[test]
    fn wrap_angle_keeps_an_angle_inside_0_to_360_to_the_bit() {
        for a in [0.0f32, -0.0, 1e-30, 9.0, 179.99, 359.99, FULL_TURN] {
            assert_eq!(wrap_angle(a).to_bits(), a.to_bits(), "{a}");
        }
    }

    /// 0x004EDD91..0x004EDDA2: a negative angle has 360 added, a float each time, while it is below 0, so a tiny negative
    /// rounds to 360 itself and a whole negative turn lands on 0.
    #[test]
    fn wrap_angle_adds_turns_to_a_negative_angle() {
        assert_eq!(wrap_angle(-90.0), 270.0);
        assert_eq!(wrap_angle(-FULL_TURN), 0.0);
        assert_eq!(wrap_angle(-720.0), 0.0);
        assert_eq!(wrap_angle(-450.0), 270.0);
        assert_eq!(wrap_angle(-1e-6), FULL_TURN);
        // One float step at a time, each sum rounded to a float.
        let a = -370.3f32;
        assert_eq!(wrap_angle(a), (a + FULL_TURN) + FULL_TURN);
    }

    /// 0x004EDDC4..0x004EDDD7: an angle above 360 has 360 taken off while it is above 360, so a positive multiple of 360
    /// stops at 360, not 0.
    #[test]
    fn wrap_angle_takes_turns_off_an_angle_above_360_stopping_at_360() {
        assert_eq!(wrap_angle(720.0), FULL_TURN);
        assert_eq!(wrap_angle(1080.0), FULL_TURN);
        assert_eq!(wrap_angle(450.0), 90.0);
        assert_eq!(wrap_angle(800.5), 80.5);
        let a = 1000.3f32;
        assert_eq!(wrap_angle(a), (a - FULL_TURN) - FULL_TURN);
    }

    /// An angle that is not a number: both compares are unordered, so neither loop runs (0x004EDD8B, 0x004EDDBB) and NaN
    /// is stored back (0x007CAD42).
    #[test]
    fn wrap_angle_keeps_nan() {
        assert!(wrap_angle(f32::NAN).is_nan());
    }

    /// `GetBodiesInArc` (0x007CC4F0) wraps its start and end (`WrapAngle` 0x007CAD20): with the owner facing +Y, an arc of 0 to
    /// 360 keeps its end at 360, a whole ring that lists the body behind, where 360 wrapped to 0 would be no place.
    #[test]
    fn an_arc_of_0_to_360_is_the_whole_ring() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        world.get_mut(target).unwrap().orientation = Vec3::Y;
        let attacker = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
        spot(&mut world, attacker, target, &|_| true).unwrap();
        let bystander = creature(&mut world, Vec3::new(0.0, -1.9, 0.0));
        world.get_mut(target).unwrap().creature.perception.replace([bystander]);
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        assert_eq!(ring_facing(world.get(target).unwrap()), 0.0);
        assert_eq!(creatures_in_ring(&world, target, 0.0, FULL_TURN, false, 0), [bystander]);
        assert!(creatures_in_ring(&world, target, 0.0, 0.0, false, 0).is_empty());
    }

    /// 0x006A8EE0 over a level with no walk grid: no place of the ring fits (the circle test answers 0, 0x00A46FE0), so
    /// the ring has no room.
    #[test]
    fn the_melee_ring_has_no_place_without_a_walk_grid() {
        let mut world = World::default();
        let attacker = creature(&mut world, Vec3::ZERO);
        let target = creature(&mut world, Vec3::X);
        let mut f = Functions::new(&mut world);
        assert_eq!(melee_place(&mut f, attacker, target), None);
    }

    /// A creature in the hero's area, so at an AI level and updated (a ring's refresh is its owner's update's).
    fn creature(world: &mut World, at: Vec3) -> u32 {
        let area = world.get(world.hero()).unwrap().area;
        world.add(ObjectType::Creature, "c", "c", area, at)
    }

    /// The ring's place on level ground at the creatures' height (0): `fits` is whether the grid's circle about a point is clear.
    fn spot(world: &mut World, a: u32, t: u32, fits: &dyn Fn(Vec2) -> bool) -> Option<Vec2> {
        melee_ring_spot(&mut crate::world::game::human_spaces(world), a, t, true, &|p, _| {
            fits(p).then_some(0.0)
        })
    }

    fn apart(a: Vec2, b: Vec2) -> f32 {
        ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
    }

    /// Several attackers on one target get distinct places on its ring, spaced apart, at the stand
    /// radius (0.35 + 1.2 + 0.35 = 1.9 m for two humanoids).
    #[test]
    fn attackers_get_distinct_places() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let mut spots = Vec::new();
        for _ in 0..6 {
            // All starting at the same point, as the wolves do.
            let a = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
            spots.push(spot(&mut world, a, target, &|_| true).unwrap());
        }
        for (i, s) in spots.iter().enumerate() {
            assert!((apart(*s, Vec2::new(0.0, 0.0)) - 1.9).abs() < 1e-3);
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
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
        let b = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
        let first = spot(&mut world, a, target, &|_| true).unwrap();
        // North: place 0 (0 to 9 degrees), its middle at 4.5 degrees.
        assert!(first.x > 0.0 && first.y > 1.8, "{first:?}");
        let second = spot(&mut world, b, target, &|_| true).unwrap();
        // Place 0 held with its run of 3 (39, 0, 1) and a margin of two each side: the next free
        // place is 4 away on the -1 side first (35: counter-clockwise).
        assert!(second.x < 0.0, "{second:?}");
    }

    /// Fixture: the target's apr_base row and its `PerSpace`.
    const PLAIN_ROW: i32 = 0;
    const PLAIN_SPACE: f32 = 0.35;
    /// Fixture: an attacker's apr_base row with a wider `PerSpace`.
    const WIDE_ROW: i32 = 1;
    const WIDE_SPACE: f32 = 1.0;
    /// Fixture: an attacker's apr_base row with the plain space and a `MeleeRingOffset` under [`MOST_OFFSET`].
    const OFFSET_ATTACKER_ROW: i32 = 2;
    const ATTACKER_OFFSET: f32 = 0.3;

    /// apr_base rows [`PLAIN_ROW`], [`WIDE_ROW`] and [`OFFSET_ATTACKER_ROW`]; no meleering table.
    const SPOT_TABLES: crate::test_support::Tables = crate::test_support::Tables {
        floats: &[
            (TABLE_APPEARANCE, "PerSpace", WIDE_ROW, WIDE_SPACE),
            (TABLE_APPEARANCE, "PerSpace", crate::test_support::ANY, PLAIN_SPACE),
            (
                TABLE_APPEARANCE,
                "MeleeRingOffset",
                OFFSET_ATTACKER_ROW,
                ATTACKER_OFFSET,
            ),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// `MeleeRingSpot` of `attacker` on `target`'s rings over [`SPOT_TABLES`], every point fitting.
    fn ask(world: &mut World, attacker: u32, target: u32, claim: bool) -> Option<Vec2> {
        let mut f = Functions::new(world);
        f.data = Some(&SPOT_TABLES);
        melee_ring_spot(&mut f, attacker, target, claim, &|_, _| Some(0.0))
    }

    /// A creature of apr_base row `row` at `at`.
    fn of_row(world: &mut World, row: i32, at: Vec3) -> u32 {
        let c = creature(world, at);
        world.get_mut(c).unwrap().appearance = row;
        c
    }

    /// The stand distance from the target's centre for an attacker of `space` and `offset`: the target's ring radius
    /// ([`PLAIN_SPACE`] + [`RING_EXTRA`]) less 0.1, plus both (`0x007CBA90`).
    fn stand(space: f32, offset: f32) -> f32 {
        PLAIN_SPACE + RING_EXTRA - 0.1 + space + offset
    }

    /// 0x006A8EFC: `GetCreatureById` (0x005D58C0) answers a creature only, so an attacker id naming a placeable, or no
    /// object, is given no place and claims nothing.
    #[test]
    fn melee_ring_spot_0x006a8ee0_an_attacker_that_is_no_creature_gets_nothing() {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 0.0, 0.0));
        let area = world.get(target).unwrap().area;
        let chest = world.add(ObjectType::Placeable, "p", "p", area, Vec3::new(0.0, 5.0, 0.0));
        let missing = (1..u32::MAX).find(|id| world.get(*id).is_none()).unwrap();
        for nobody in [chest, missing] {
            assert_eq!(ask(&mut world, nobody, target, true), None);
            assert!(world.melee.holders(target, 0).is_empty());
        }
    }

    /// 0x006A8F6B, 0x006A8F61: the target's rings (this+0xB44) are asked from the attacker's position (+0x120): an attacker
    /// due north is given place 0 (its middle at 4.5 degrees), one due east place 10, each at the stand distance.
    #[test]
    fn melee_ring_spot_0x006a8ee0_asks_the_targets_ring_from_the_attackers_position() {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::new(10.0, 10.0, 0.0));
        let north = of_row(&mut world, PLAIN_ROW, Vec3::new(10.0, 15.0, 0.0));
        let east = of_row(&mut world, PLAIN_ROW, Vec3::new(15.0, 10.0, 0.0));
        let centre = Vec2::new(10.0, 10.0);
        let d = stand(PLAIN_SPACE, 0.0);
        for (who, degrees) in [(north, STEP / 2.0), (east, 90.0 + STEP / 2.0)] {
            let got = ask(&mut world, who, target, false).unwrap();
            let (s, c) = degrees.to_radians().sin_cos();
            let want = centre + Vec2::new(s, c) * d;
            assert!(apart(got, want) < 1e-4, "{got:?} against {want:?}");
        }
    }

    /// 0x006A8F53: the stand distance takes the attacker's own personal space (slot 0x9C, `PersonalSpace`): a wider attacker
    /// stands farther out by the difference.
    #[test]
    fn melee_ring_spot_0x006a8ee0_takes_the_attackers_personal_space() {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 0.0, 0.0));
        let wide = of_row(&mut world, WIDE_ROW, Vec3::new(0.0, 5.0, 0.0));
        let got = ask(&mut world, wide, target, false).unwrap();
        assert!((got.length() - stand(WIDE_SPACE, 0.0)).abs() < 1e-4, "{got:?}");
    }

    /// 0x006A8F0F: the stand distance takes the attacker's own ring 0 offset (`MeleeRings::At(0)` +0x24 on its own +0xB44,
    /// its `MeleeRingOffset`), not the target's.
    #[test]
    fn melee_ring_spot_0x006a8ee0_takes_the_attackers_ring_offset() {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 0.0, 0.0));
        let a = of_row(&mut world, OFFSET_ATTACKER_ROW, Vec3::new(0.0, 5.0, 0.0));
        let got = ask(&mut world, a, target, false).unwrap();
        assert!(
            (got.length() - stand(PLAIN_SPACE, ATTACKER_OFFSET * OFFSET_SHARE)).abs() < 1e-4,
            "{got:?}"
        );
    }

    /// 0x006A8F35, 0x006A8F46: argument 4, passed on as `ClaimNearest`'s last, claims the place when set and only finds it
    /// when clear: the same place, the ring marked only by the claim.
    #[test]
    fn melee_ring_spot_0x006a8ee0_claims_only_when_asked() {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 0.0, 0.0));
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
        let found = ask(&mut world, a, target, false).unwrap();
        assert!(world.melee.holders(target, 0).is_empty());
        let claimed = ask(&mut world, a, target, true).unwrap();
        assert_eq!(found, claimed);
        assert_eq!(
            world
                .melee
                .holders(target, 0)
                .iter()
                .map(|(h, _)| *h)
                .collect::<Vec<_>>(),
            [a]
        );
    }

    /// Fixture: the apr_base row of a creature with two rings.
    const TWO_RING_ROW: i32 = 7;
    /// Fixture: its `PerSpace` and its ring 1's `Radius`, so both rings have one radius.
    const TWO_RING_SPACE: f32 = 0.5;
    /// Fixture: ring 1's crust node id (`CrustID`).
    const TWO_RING_NODE: i32 = 40;

    /// Row [`TWO_RING_ROW`]: ring 0 of `PerSpace` [`TWO_RING_SPACE`] disabled from 0 to `ring0_end`, ring 1 (`meleering1`, on
    /// node [`TWO_RING_NODE`]) of `Radius` [`TWO_RING_SPACE`] disabled from 0 to `ring1_end`; every other row a `PerSpace` of
    /// [`PLAIN_SPACE`] with no ring offset.
    struct TwoRingTables {
        ring0_end: f32,
        ring1_end: f32,
    }

    /// Both rings open (an arc of 0 to 0 closes no place).
    const OPEN_RINGS: TwoRingTables = TwoRingTables {
        ring0_end: 0.0,
        ring1_end: 0.0,
    };

    impl crate::world::game::Data for TwoRingTables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == TABLE_MELEERING + 1 && column == "CrustID" && row == TWO_RING_ROW).then_some(TWO_RING_NODE)
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            let ring1 = TABLE_MELEERING + 1;
            match (table, column, row) {
                (TABLE_APPEARANCE, "PerSpace", TWO_RING_ROW) => Some(TWO_RING_SPACE),
                (TABLE_APPEARANCE, "PerSpace", _) => Some(PLAIN_SPACE),
                (TABLE_APPEARANCE, "MeleeRingDisabledStart", TWO_RING_ROW) => Some(0.0),
                (TABLE_APPEARANCE, "MeleeRingDisabledEnd", TWO_RING_ROW) => Some(self.ring0_end),
                (t, "Radius", TWO_RING_ROW) if t == ring1 => Some(TWO_RING_SPACE),
                (t, "MeleeRingDisabledStart", TWO_RING_ROW) if t == ring1 => Some(0.0),
                (t, "MeleeRingDisabledEnd", TWO_RING_ROW) if t == ring1 => Some(self.ring1_end),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == TABLE_MELEERING + 1).then_some(8)
        }
    }

    /// A creature of [`TWO_RING_ROW`] at `at`, its ring 1 on a node at `node`.
    fn two_ring_target(world: &mut World, at: Vec3, node: Vec3) -> u32 {
        let t = of_row(world, TWO_RING_ROW, at);
        world.get_mut(t).unwrap().creature.crust_nodes = vec![(TWO_RING_NODE, node)];
        t
    }

    /// `MeleeRingSpot` of `attacker` on `target`'s rings over `tables`, every point fitting at height 0.
    fn ask_two(world: &mut World, tables: &TwoRingTables, attacker: u32, target: u32, claim: bool) -> Option<Vec2> {
        let mut f = Functions::new(world);
        f.data = Some(tables);
        melee_ring_spot(&mut f, attacker, target, claim, &|_, _| Some(0.0))
    }

    /// The claimant ids of `target`'s ring `ring`.
    fn holder_ids(world: &World, target: u32, ring: usize) -> Vec<u32> {
        world.melee.holders(target, ring).iter().map(|(h, _)| *h).collect()
    }

    /// The stand distance from a ring of [`TWO_RING_SPACE`] for a plain attacker (`MeleeRing::Claim` 0x007CC2FE..0x007CC313).
    fn two_ring_stand() -> f32 {
        stand_radius(ring_radius(TWO_RING_SPACE), PLAIN_SPACE, 0.0)
    }

    /// 0x007CC5D9..0x007CC5E5: with `claim` set, `MeleeRings::ReleaseClaim` runs on this target's container first: the
    /// attacker's old run due north on A is gone and its one listing is the new run due east, while its claim on B stays.
    #[test]
    fn melee_rings_claim_nearest_0x007cc5b0_a_claim_releases_the_attacker_on_this_target_only() {
        let mut world = World::default();
        let a_target = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 0.0, 0.0));
        let b_target = of_row(&mut world, PLAIN_ROW, Vec3::new(10.0, 0.0, 0.0));
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
        ask(&mut world, a, a_target, true).unwrap();
        ask(&mut world, a, b_target, true).unwrap();
        let on_b = world.melee.holders(b_target, 0);
        world.get_mut(a).unwrap().position = Vec3::new(5.0, 0.0, 0.0);
        ask(&mut world, a, a_target, true).unwrap();
        let on_a = world.melee.holders(a_target, 0);
        assert_eq!(on_a.len(), 1, "{on_a:?}");
        assert_eq!(on_a[0].0, a);
        assert!(on_a[0].1 > 80.0 && on_a[0].1 < 100.0, "{on_a:?}");
        let ring = &world.melee.by_target[&a_target][0];
        for p in [39, 0, 1] {
            assert_ne!(ring.claim[p], a, "place {p} still claimed");
        }
        assert_eq!(world.melee.holders(b_target, 0), on_b);
    }

    /// 0x007CC5DE: with `claim` clear the release is jumped over: a find from elsewhere leaves the attacker's claim as it was,
    /// and a find from where it claimed answers its own place, its own holds being free to it.
    #[test]
    fn melee_rings_claim_nearest_0x007cc5b0_a_find_keeps_the_attackers_own_holds() {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 0.0, 0.0));
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
        let claimed = ask(&mut world, a, target, true).unwrap();
        let before = world.melee.by_target[&target][0].claim;
        let held = world.melee.holders(target, 0);
        assert_eq!(ask(&mut world, a, target, false), Some(claimed));
        world.get_mut(a).unwrap().position = Vec3::new(5.0, 0.0, 0.0);
        ask(&mut world, a, target, false).unwrap();
        assert_eq!(world.melee.by_target[&target][0].claim, before);
        assert_eq!(world.melee.holders(target, 0), held);
    }

    /// 0x007CBCA0 then the sort 0x007CC0B0: the rings are tried by distance less radius, nearest first. Ring 1, 5 m off, is
    /// tried before ring 0, 15 m off, though ring 0 comes first in ring order: the place is on ring 1.
    #[test]
    fn melee_rings_claim_nearest_0x007cc5b0_tries_the_nearest_ring_first() {
        let mut world = World::default();
        let node = Vec3::new(20.0, 0.0, 0.0);
        let target = two_ring_target(&mut world, Vec3::ZERO, node);
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(15.0, 0.0, 0.0));
        let got = ask_two(&mut world, &OPEN_RINGS, a, target, true).unwrap();
        assert!((apart(got, node.xy()) - two_ring_stand()).abs() < 1e-4, "{got:?}");
        assert_eq!(holder_ids(&world, target, 1), [a]);
    }

    /// 0x007CC0B0: equal keys keep their ring order. Both rings are 2 m from the attacker with one radius, so ring 0 is tried
    /// first and claimed, whether the creature stands at 0 and its node at 4 or the other way round.
    #[test]
    fn melee_rings_claim_nearest_0x007cc5b0_tries_the_lower_ring_of_equal_keys_first() {
        for (at, node) in [
            (Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0)),
            (Vec3::new(4.0, 0.0, 0.0), Vec3::ZERO),
        ] {
            let mut world = World::default();
            let target = two_ring_target(&mut world, at, node);
            let a = of_row(&mut world, PLAIN_ROW, Vec3::new(2.0, 0.0, 0.0));
            ask_two(&mut world, &OPEN_RINGS, a, target, true).unwrap();
            assert_eq!(holder_ids(&world, target, 0), [a], "creature at {at:?}");
            assert!(holder_ids(&world, target, 1).is_empty(), "creature at {at:?}");
        }
    }

    /// 0x007CC69C..0x007CC6A8: a ring whose claim fails is passed over for the next. Ring 1, nearest, is disabled all round
    /// (0 to 360, refused at once by `MeleeRing::Claim` 0x007CC2E2), so the place is on ring 0, the next nearest.
    #[test]
    fn melee_rings_claim_nearest_0x007cc5b0_passes_over_a_ring_whose_claim_fails() {
        let mut world = World::default();
        let node = Vec3::new(20.0, 0.0, 0.0);
        let target = two_ring_target(&mut world, Vec3::ZERO, node);
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(15.0, 0.0, 0.0));
        let closed1 = TwoRingTables {
            ring0_end: 0.0,
            ring1_end: FULL_TURN,
        };
        let got = ask_two(&mut world, &closed1, a, target, true).unwrap();
        assert!((got.length() - two_ring_stand()).abs() < 1e-4, "{got:?}");
        assert_eq!(holder_ids(&world, target, 0), [a]);
        assert!(holder_ids(&world, target, 1).is_empty());
    }

    /// 0x007CC69C JNZ 0x007CC6CB: the first ring whose claim succeeds ends the search, its place answered; the rings after it
    /// are not tried, so with both open only the nearest, ring 1, is marked, and ring 0 holds nothing.
    #[test]
    fn melee_rings_claim_nearest_0x007cc5b0_stops_at_the_first_ring_that_gives_a_place() {
        let mut world = World::default();
        let node = Vec3::new(20.0, 0.0, 0.0);
        let target = two_ring_target(&mut world, Vec3::ZERO, node);
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(15.0, 0.0, 0.0));
        ask_two(&mut world, &OPEN_RINGS, a, target, true).unwrap();
        let rings = &world.melee.by_target[&target];
        assert!(rings[1].claim.contains(&a));
        assert!(!rings[0].claim.contains(&a));
        assert!(!rings[0].margin.contains(&a));
        assert!(holder_ids(&world, target, 0).is_empty());
    }

    /// 0x007CC6AA..0x007CC6B3: with no ring giving a place the answer is false and no ring is marked; the release made first
    /// (0x007CC5E5) still stands, so the attacker's earlier claim on ring 1 is gone.
    #[test]
    fn melee_rings_claim_nearest_0x007cc5b0_no_ring_gives_nothing_and_the_release_stands() {
        let mut world = World::default();
        let node = Vec3::new(20.0, 0.0, 0.0);
        let target = two_ring_target(&mut world, Vec3::ZERO, node);
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(15.0, 0.0, 0.0));
        ask_two(&mut world, &OPEN_RINGS, a, target, true).unwrap();
        assert_eq!(holder_ids(&world, target, 1), [a]);
        let closed = TwoRingTables {
            ring0_end: FULL_TURN,
            ring1_end: FULL_TURN,
        };
        assert_eq!(ask_two(&mut world, &closed, a, target, true), None);
        for (i, ring) in world.melee.by_target[&target].iter().enumerate() {
            assert!(!ring.claim.contains(&a), "ring {i} claim");
            assert!(!ring.margin.contains(&a), "ring {i} margin");
            assert!(holder_ids(&world, target, i).is_empty(), "ring {i} claimants");
        }
    }

    /// 0x007CC668..0x007CC695: each ring's claim is passed the caller's claim byte as it is, so a find marks no ring: neither
    /// the nearest when it gives the place, nor the one it is passed over for when that one fails.
    #[test]
    fn melee_rings_claim_nearest_0x007cc5b0_a_find_marks_no_ring() {
        let closed1 = TwoRingTables {
            ring0_end: 0.0,
            ring1_end: FULL_TURN,
        };
        for tables in [&OPEN_RINGS, &closed1] {
            let mut world = World::default();
            let target = two_ring_target(&mut world, Vec3::ZERO, Vec3::new(20.0, 0.0, 0.0));
            let a = of_row(&mut world, PLAIN_ROW, Vec3::new(15.0, 0.0, 0.0));
            assert!(ask_two(&mut world, tables, a, target, false).is_some());
            let unmarked = world
                .melee
                .by_target
                .get(&target)
                .is_none_or(|rings| rings.iter().all(|r| !r.claim.contains(&a) && !r.margin.contains(&a)));
            assert!(unmarked);
            assert!(holder_ids(&world, target, 0).is_empty());
            assert!(holder_ids(&world, target, 1).is_empty());
        }
    }

    /// Fixture: the cells on a side of the lift test's open grid, 20 m of 0.5 m cells.
    const LIFT_SIDE: i32 = 40;
    /// Fixture: an open cell's byte (kind 1).
    const OPEN_CELL: u8 = 1;

    /// 0x006A8F25..0x006A8F30, 0x006A8F7D..0x006A8F81: an attacker standing on its own place has its stamp lifted
    /// (`MovementPath::LiftObstacle` 0x00A627D0) for the claim, so the place under it fits, and placed again after
    /// (`PlaceObstacle` 0x006A3BC0); with the stamp left on the grid that place does not fit. An attacker with no stamp
    /// (its path's +0x40 clear) has none placed.
    #[test]
    fn melee_ring_spot_0x006a8ee0_lifts_the_attackers_own_stamp_for_the_claim_and_places_it_again() {
        use crate::ai::pathfinding::CreatureStamp;
        use crate::ai::pathfinding::grid::WalkGrid;
        let mut world = World::default();
        let centre = Vec2::new(10.0, 10.0);
        let target = of_row(&mut world, PLAIN_ROW, centre.extend(0.0));
        // The middle of place 0, at the stand distance: where an attacker due north is sent.
        let (s, c) = (STEP / 2.0).to_radians().sin_cos();
        let want = centre + Vec2::new(s, c) * stand(PLAIN_SPACE, 0.0);
        let a = of_row(&mut world, PLAIN_ROW, want.extend(0.0));
        let unstamped = of_row(&mut world, PLAIN_ROW, Vec3::new(15.0, 10.0, 0.0));
        let mut grid = WalkGrid::test_grid(vec![OPEN_CELL; (LIFT_SIDE * LIFT_SIDE) as usize], LIFT_SIDE);
        let stamp = CreatureStamp {
            position: want,
            personal_space: PLAIN_SPACE,
            ghost: false,
            soft: false,
        };
        grid.place_creature(a, stamp);
        let area = world.get(a).unwrap().area;
        world.set_walk_grid(
            area,
            grid,
            std::sync::Arc::new(crate::world::objects::walk_patch::test_types::OneType::default()),
        );
        let mut f = Functions::new(&mut world);
        f.data = Some(&SPOT_TABLES);
        // The stamp left on the grid: the place under the attacker is not given.
        let blocked = melee_ring_place(&mut f, a, target, false, RingFit::WalkGrid).map(Vec3::xy);
        assert!(blocked.is_none_or(|p| apart(p, want) > 1e-3), "{blocked:?}");
        // The function's own way: lifted for the claim, the place under it fits.
        let got = melee_place(&mut f, a, target).unwrap();
        assert!(apart(got, want) < 1e-4, "{got:?} against {want:?}");
        // Placed again: the stamp is the attacker's, and its cells block as before.
        let grid = f.world.walk_grid(area).unwrap();
        assert_eq!(grid.creature_stamp(a), Some(&stamp));
        assert!(!grid.is_free_with(want, PLAIN_SPACE, true, false));
        // An attacker with no stamp is given a place and no stamp.
        assert!(melee_place(&mut f, unstamped, target).is_some());
        assert_eq!(f.world.walk_grid(area).unwrap().creature_stamp(unstamped), None);
    }

    /// The stand point's retry (`0x007CBA90`): the radius steps in by max(0.1 * (den - dist), 0.01), a floor, and gives up when
    /// r <= dist.
    #[test]
    fn the_retry_steps_by_at_least_a_centimetre_and_gives_up_at_the_attacker() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        // Inside by 0.9 m: the step is 0.09 (not the 0.01 a clamp would give), so the first point that fits is at 1.81.
        let a = creature(&mut world, Vec3::new(0.0, 1.0, 0.0));
        let got = spot(&mut world, a, target, &|p| apart(p, Vec2::new(0.0, 0.0)) <= 1.85).unwrap();
        assert!((apart(got, Vec2::new(0.0, 0.0)) - 1.81).abs() < 1e-3, "{got:?}");
        // At 1.85 the step is the floor 0.01: 1.89, 1.88, ..., 1.86 are tried, and 1.85 is not (r <= dist): nothing fits.
        let b = creature(&mut world, Vec3::new(0.0, 1.85, 0.0));
        assert!(spot(&mut world, b, target, &|p| apart(p, Vec2::new(0.0, 0.0)) <= 1.84).is_none());
    }

    /// A body counts within the ring's stored radius plus its PersonalSpace of the centre, the bound included (0x004EB340),
    /// and inside the radius it is placed on the radius; a place it covers loses its claim. With 1.5 + 0.5, exactly 2 m, a
    /// body 2.0 m away is in. The test is on the point after it is put on the radius (0x007CC9F5, 0x007CC74A).
    #[test]
    fn a_body_counts_within_the_stored_radius_and_its_space() {
        let run = body_places(Vec2::new(0.0, 0.0), 1.5, Vec2::new(0.0, 2.0), 0.5, &[false; PLACES]);
        assert!(run.contains(&0), "exactly the bound is within it: {run:?}");
        let run = body_places(Vec2::new(0.0, 0.0), 1.5, Vec2::new(0.0, 2.25), 0.5, &[false; PLACES]);
        assert!(run.is_empty(), "{run:?}");
        let run = body_places(Vec2::new(0.0, 0.0), 1.65, Vec2::new(0.0, 1.99), 0.35, &[false; PLACES]);
        assert!(run.contains(&0), "{run:?}");
        // Inside the radius `MarkPerceivedBody` (0x007CC870) puts it on the radius: the same places as a body standing on it.
        let geom = plain_geom(Vec3::ZERO, 1.65);
        let mark = |at: Vec3, width: f32| {
            let mut ring = Ring::default();
            ring.mark_perceived_body(&geom, 7, at, width);
            bodies_of(&ring, 7)
        };
        let inside = mark(Vec3::new(0.0, 0.5, 0.0), 0.35);
        assert!(inside.contains(&0), "{inside:?}");
        assert_eq!(inside, mark(Vec3::new(0.0, 1.65, 0.0), 0.35));
        // The point on the radius is the one tested: 0.5 m from the centre is within 1.65 - 0.25, the radius is not.
        assert!(mark(Vec3::new(0.0, 0.5, 0.0), -0.25).is_empty());
        // A body not within the bound covers nothing and marks nothing.
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
        let held = spot(&mut world, a, target, &|_| true).unwrap();
        let near = creature(&mut world, Vec3::new(held.x * 0.9, held.y * 0.9, 0.0));
        world.get_mut(target).unwrap().creature.perception.replace([near]);
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        let ring = &world.melee.by_target.get(&target).unwrap()[0];
        assert!(ring.body.contains(&near));
        assert!(ring.guard.contains(&near), "the guard marks beyond the run's ends");
        let covered = ring.body.iter().position(|b| *b == near).unwrap();
        assert_eq!(ring.claim[covered], OBJECT_INVALID, "a claim under a body is gone");
    }

    /// The refresh is the owner's update's (`CCCreature::Update` 0x006BE4B0, its statue block, 0x006BE83B): an owner whose
    /// update does not run (a statue here; equally one the time slice leaves out) keeps its ring as it was.
    #[test]
    fn a_ring_is_refreshed_only_in_its_owners_update() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
        let held = spot(&mut world, a, target, &|_| true).unwrap();
        let near = creature(&mut world, Vec3::new(held.x * 0.9, held.y * 0.9, 0.0));
        world.get_mut(target).unwrap().creature.perception.replace([near]);
        world.get_mut(target).unwrap().state.insert("statue", 1);
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        assert!(!world.melee.by_target.get(&target).unwrap()[0].body.contains(&near));
        world.get_mut(target).unwrap().state.insert("statue", 0);
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        assert!(world.melee.by_target.get(&target).unwrap()[0].body.contains(&near));
    }

    /// Near-only places (`RefreshMeleeRing` `0x006AC510`, `MeleeRing::PlaceFree` `0x007CAED0`): a ring whose wedges hold a wall
    /// cell refuses those places to an attacker outside the stand radius and gives them to one inside it; a first claim on a
    /// fresh ring sees no marks (`MeleeRing::Clear` `0x007CBDD0`); a body's run stops at a near-only place.
    #[test]
    fn near_only_places_are_for_attackers_inside_the_stand_radius() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        // A wall on the east half: every wedge whose triangle reaches x > 0.2 is cut off.
        let ring_clear = |_: Vec2, _: f32| false;
        let wedge_clear = |t: [Vec2; 3]| t.iter().all(|p| p.x <= 0.2);
        let walls = RingWalls {
            ring_clear: &ring_clear,
            wedge_clear: &wedge_clear,
            cell_height: &|_| 0.0,
        };
        // The first claim, from the east, on a ring nobody holds: no marks yet, so it takes its own bearing's place.
        let first = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
        let got = spot(&mut world, first, target, &|_| true).unwrap();
        assert!(got.x > 1.8, "{got:?}");
        refresh_bodies(&mut Functions::new(&mut world), &walls);
        let ring = &world.melee.by_target.get(&target).unwrap()[0];
        // Places 0 to 19 (bearings 0 to 180, the east) are near-only, 20 to 39 not.
        assert!(
            ring.near[..20].iter().all(|n| *n) && ring.near[20..].iter().all(|n| !*n),
            "{:?}",
            ring.near
        );
        // A second from the east, 5 m off: only the west half is free to it.
        let far = creature(&mut world, Vec3::new(5.0, 0.5, 0.0));
        let got = spot(&mut world, far, target, &|_| true).unwrap();
        assert!(got.x < 0.0, "{got:?}");
        // One inside the stand radius (1.9 m for two humanoids; at 1.4 m) may take an east place.
        let near = creature(&mut world, Vec3::new(1.0, -1.0, 0.0));
        let got = spot(&mut world, near, target, &|_| true).unwrap();
        assert!(got.x > 0.0, "{got:?}");
        // A body's run stops at a near-only place: one just west of north (place 39) does not spread east onto place 0.
        let mut marks = [false; PLACES];
        marks[0] = true;
        let run = body_places(Vec2::new(0.0, 0.0), 1.65, Vec2::new(-0.1, 1.9), 0.35, &marks);
        assert!(!run.contains(&0) && !run.contains(&1), "{run:?}");
        let open = body_places(Vec2::new(0.0, 0.0), 1.65, Vec2::new(-0.1, 1.9), 0.35, &[false; PLACES]);
        assert!(open.contains(&0), "{open:?}");
        // With no wall about the centre at all, every mark goes.
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        assert!(world.melee.by_target.get(&target).unwrap()[0].near.iter().all(|n| !*n));
    }

    /// `RefreshMeleeRing` 0x006AC579 and 0x006AC583: a ring left with no claimant, and not UpdateAlways, is emptied
    /// (`MeleeRing::Clear` 0x007CBDD0), its near-only marks with it, though the walls that made them are still there; while
    /// it has a claimant the walls' marks are made (0x006AC659 not taken, the wedge loop 0x006AC67F, 0x006AC69E and
    /// 0x006AC787, its index checks 0x006AC68A, 0x006AC6A8, 0x006AC6CA, 0x006AC6F3, 0x006AC716 and 0x006AC749 always in
    /// range).
    #[test]
    fn a_ring_with_no_claimant_is_emptied_of_its_marks() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let ring_clear = |_: Vec2, _: f32| false;
        let wedge_clear = |t: [Vec2; 3]| t.iter().all(|p| p.x <= 0.2);
        let walls = RingWalls {
            ring_clear: &ring_clear,
            wedge_clear: &wedge_clear,
            cell_height: &|_| 0.0,
        };
        let a = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
        spot(&mut world, a, target, &|_| true).unwrap();
        refresh_bodies(&mut Functions::new(&mut world), &walls);
        assert!(world.melee.by_target.get(&target).unwrap()[0].near.iter().any(|n| *n));
        world.melee.release(a, Some(target));
        // `MeleeRings::ReleaseClaim` 0x007CC060 empties nothing: the near-only marks stay until the owner's refresh.
        assert!(world.melee.by_target.get(&target).unwrap()[0].near.iter().any(|n| *n));
        refresh_bodies(&mut Functions::new(&mut world), &walls);
        // The refresh's `MeleeRing::Clear` (0x007CBDD0): Paragon then keeps no entry, a ring as `BuildPlaces` made it.
        assert!(!world.melee.by_target.contains_key(&target));
    }

    /// `MeleeRings::ReleaseClaim` 0x007CC060 calls only 0x007CC000 (CALL at 0x007CC096), whose stores are the claim (+0x18),
    /// the margin (+0x1C) and the claimant list: a ring its only claimant leaves keeps its body, guard and near-only marks.
    #[test]
    fn melee_rings_release_claim_0x007cc060_keeps_a_ring_left_with_no_claimant_marked() {
        let mut world = World::default();
        let target = claimed_target(&mut world);
        let a = world.melee.holders(target, 0)[0].0;
        let body = creature(&mut world, Vec3::new(0.0, -5.0, 0.0));
        let ring = &mut world.melee.by_target.get_mut(&target).unwrap()[0];
        ring.body[20] = body;
        ring.body_distance[20] = 1.5;
        ring.guard[18] = body;
        ring.near[25] = true;
        world.melee.release(a, Some(target));
        assert!(world.melee.holders(target, 0).is_empty());
        let ring = &world.melee.by_target.get(&target).unwrap()[0];
        assert_eq!((ring.body[20], ring.body_distance[20]), (body, 1.5));
        assert_eq!(ring.guard[18], body);
        assert!(ring.near[25]);
    }

    /// `MeleeRings::ClaimNearest` (0x007CC5B0) releases the attacker on the target's rings (0x007CC5E5, 0x007CC060) and then
    /// claims: the sole claimant's release leaves the bodies there, so its new claim avoids the places a body covers (its
    /// whole old run due north, now under a body) even though no other claimant holds the ring.
    #[test]
    fn melee_rings_release_claim_0x007cc060_a_claim_after_the_choices_release_sees_the_bodies() {
        let mut world = World::default();
        let target = claimed_target(&mut world);
        let a = world.melee.holders(target, 0)[0].0;
        let claim = |r: &Ring| r.claim;
        let old = held_by(&world, target, a, claim);
        assert!(!old.is_empty());
        let body = creature(&mut world, Vec3::new(0.0, 10.0, 0.0));
        let ring = &mut world.melee.by_target.get_mut(&target).unwrap()[0];
        for &p in &old {
            ring.body[p] = body;
            ring.body_distance[p] = 1.5;
        }
        spot(&mut world, a, target, &|_| true).unwrap();
        let run = held_by(&world, target, a, claim);
        assert!(!run.is_empty());
        assert!(run.iter().all(|p| !old.contains(p)), "{run:?} over {old:?}");
        assert_eq!(held_by(&world, target, body, |r| r.body), old);
    }

    /// A ring on which `a` claims place 4 (margin on 3) and `b` place 30 (margin on 31), both its claimants.
    fn ring_of_two(a: u32, b: u32) -> Ring {
        let mut ring = Ring::default();
        ring.claim[4] = a;
        ring.margin[3] = a;
        ring.claim[30] = b;
        ring.margin[31] = b;
        ring.claimants = vec![(a, 4), (b, 30)];
        ring
    }

    /// The loop 0x007CC074..0x007CC0A7 runs `MeleeRing::ReleaseClaim` (CALL 0x007CC096) on every ring of the container, the
    /// last as the first: the id's claim (+0x18), margin (+0x1C) and place in the claimant list (+0x30) go from all three.
    #[test]
    fn melee_rings_release_claim_0x007cc060_releases_the_id_on_every_ring_of_the_container() {
        let (target, a, b) = (1, 7, 8);
        let mut world = World::default();
        world.melee.by_target.insert(target, vec![ring_of_two(a, b); 3]);
        world.melee.release(a, Some(target));
        for (i, ring) in world.melee.by_target[&target].iter().enumerate() {
            assert!(!ring.claim.contains(&a), "ring {i} claim");
            assert!(!ring.margin.contains(&a), "ring {i} margin");
            assert!(ring.claimants.iter().all(|(h, _)| *h != a), "ring {i} claimants");
        }
    }

    /// The id pushed at 0x007CC095 is the only one released (0x007CC020 compares each claim with it): the other claimant
    /// keeps its claim, margin and place in the list on every ring.
    #[test]
    fn melee_rings_release_claim_0x007cc060_leaves_another_claimant_on_every_ring() {
        let (target, a, b) = (1, 7, 8);
        let mut world = World::default();
        world.melee.by_target.insert(target, vec![ring_of_two(a, b); 3]);
        world.melee.release(a, Some(target));
        for (i, ring) in world.melee.by_target[&target].iter().enumerate() {
            assert_eq!(ring.claim[30], b, "ring {i}");
            assert_eq!(ring.margin[31], b, "ring {i}");
            assert_eq!(ring.claimants, [(b, 30)], "ring {i}");
        }
    }

    /// The rings walked are the container's own (this, EDI at 0x007CC062: one target's +0xB44): the id's places on another
    /// target's rings stay, claim, margin and claimant.
    #[test]
    fn melee_rings_release_claim_0x007cc060_leaves_the_ids_places_on_another_targets_rings() {
        let (target, other, a, b) = (1, 2, 7, 8);
        let mut world = World::default();
        world.melee.by_target.insert(target, vec![ring_of_two(a, b)]);
        world.melee.by_target.insert(other, vec![ring_of_two(a, b)]);
        world.melee.release(a, Some(target));
        assert!(held_by(&world, target, a, |r| r.claim).is_empty());
        assert_eq!(held_by(&world, other, a, |r| r.claim), [4]);
        assert_eq!(held_by(&world, other, a, |r| r.margin), [3]);
        assert_eq!(world.melee.by_target[&other][0].claimants, [(a, 4), (b, 30)]);
    }

    /// A container with no ring (size 0 at 0x007CC066, JBE 0x007CC06D) is left as it is, and an id that holds nothing on
    /// the rings changes none of them; a target with no container in Paragon gets none made.
    #[test]
    fn melee_rings_release_claim_0x007cc060_with_no_ring_or_nothing_held_changes_nothing() {
        let (bare, target, absent, a, b, stranger) = (1, 2, 3, 7, 8, 9);
        let mut world = World::default();
        world.melee.by_target.insert(bare, Vec::new());
        world.melee.by_target.insert(target, vec![ring_of_two(a, b); 2]);
        world.melee.release(stranger, Some(bare));
        world.melee.release(stranger, Some(target));
        world.melee.release(stranger, Some(absent));
        assert!(world.melee.by_target[&bare].is_empty());
        assert!(!world.melee.by_target.contains_key(&absent));
        let was = ring_of_two(a, b);
        for (i, ring) in world.melee.by_target[&target].iter().enumerate() {
            assert_eq!(ring.claim, was.claim, "ring {i}");
            assert_eq!(ring.margin, was.margin, "ring {i}");
            assert_eq!(ring.claimants, was.claimants, "ring {i}");
        }
    }

    /// Appearance row 9 with `MeleeRingUpdateAlways` set on ring 0, every other column missing.
    const ALWAYS_TABLES: crate::test_support::Tables = crate::test_support::Tables {
        floats: &[(2, "MeleeRingUpdateAlways", 9, 1.0)],
        ..crate::test_support::Tables::NONE
    };

    /// A ring with every place marked: near-only, claimed by 2, margin of 3, guarded by 4, body 5 at 1.5.
    fn marked_ring() -> Ring {
        Ring {
            near: [true; PLACES],
            claim: [2; PLACES],
            margin: [3; PLACES],
            guard: [4; PLACES],
            body: [5; PLACES],
            body_distance: [1.5; PLACES],
            ..Ring::default()
        }
    }

    /// `ring` as target ring 0 after its owner's `RefreshMeleeRing` (0x006AC510), with no wall and nobody perceived, the owner
    /// of appearance row 9 under [`ALWAYS_TABLES`] when `always`.
    fn refreshed(ring: Ring, always: bool) -> Ring {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::ZERO);
        if always {
            world.get_mut(target).unwrap().appearance = 9;
        }
        world.melee.by_target.insert(target, vec![ring]);
        let tables = ALWAYS_TABLES;
        let mut f = Functions::new(&mut world);
        if always {
            f.data = Some(&tables);
        }
        refresh_melee_ring(&mut f, target, Walls::Given(&RingWalls::open()));
        // A target whose every ring the refresh emptied keeps no entry: its ring is as `BuildPlaces` made it.
        world
            .melee
            .by_target
            .get(&target)
            .map_or_else(Ring::default, |r| r[0].clone())
    }

    /// `MeleeRing::Clear` (0x007CBDD0, 0x007CBDDD `JA`): a ring with a claimant keeps its claims, margins, guard marks and
    /// bodies.
    #[test]
    fn clear_leaves_a_ring_with_a_claimant() {
        let mut ring = marked_ring();
        ring.claimants = vec![(2, 0)];
        let got = refreshed(ring, false);
        assert_eq!(got.claim, [2; PLACES]);
        assert_eq!(got.margin, [3; PLACES]);
        assert_eq!(got.guard, [4; PLACES]);
        assert_eq!(got.body, [5; PLACES]);
        assert_eq!(got.body_distance, [1.5; PLACES]);
    }

    /// 0x007CBDE9: a ring whose UpdateAlways byte (+0x28) is set is not emptied though it has no claimant.
    #[test]
    fn clear_leaves_an_update_always_ring() {
        let got = refreshed(marked_ring(), true);
        assert_eq!(got.claim, [2; PLACES]);
        assert_eq!(got.margin, [3; PLACES]);
        assert_eq!(got.guard, [4; PLACES]);
        assert_eq!(got.body, [5; PLACES]);
        assert_eq!(got.body_distance, [1.5; PLACES]);
    }

    /// 0x007CBE2E: a ring with no claimant, not UpdateAlways, loses every near-only mark.
    #[test]
    fn clear_takes_off_the_near_only_marks() {
        let got = refreshed(marked_ring(), false);
        assert_eq!(got.near, [false; PLACES]);
    }

    /// 0x007CBE45..0x007CBE4B: every body goes to -1, its distance to `NO_BODY` (65505.0, 0x00B07ECC).
    #[test]
    fn clear_frees_the_bodies() {
        let got = refreshed(marked_ring(), false);
        assert_eq!(got.body, [OBJECT_INVALID; PLACES]);
        assert_eq!(got.body_distance, [NO_BODY; PLACES]);
    }

    /// 0x007CBE61: every guard mark goes to -1.
    #[test]
    fn clear_frees_the_guard_marks() {
        let got = refreshed(marked_ring(), false);
        assert_eq!(got.guard, [OBJECT_INVALID; PLACES]);
    }

    /// 0x007CBE78, 0x007CBE92: every claim (+0x18) and margin (+0x1C) goes to -1 too, not only the bodies' marks.
    #[test]
    fn clear_frees_the_claims_and_margins() {
        let got = refreshed(marked_ring(), false);
        assert_eq!(got.claim, [OBJECT_INVALID; PLACES]);
        assert_eq!(got.margin, [OBJECT_INVALID; PLACES]);
    }

    /// 0x007CBE0F..0x007CBE98: every place, the first and the last, is as `BuildPlaces` made it.
    #[test]
    fn clear_resets_every_place() {
        let got = refreshed(marked_ring(), false);
        let fresh = Ring::default();
        for p in [0, 1, PLACES / 2, PLACES - 1] {
            assert_eq!(
                (
                    got.near[p],
                    got.claim[p],
                    got.margin[p],
                    got.guard[p],
                    got.body[p],
                    got.body_distance[p]
                ),
                (
                    fresh.near[p],
                    fresh.claim[p],
                    fresh.margin[p],
                    fresh.guard[p],
                    fresh.body[p],
                    fresh.body_distance[p]
                ),
                "place {p}"
            );
        }
    }

    /// A target's death releases nothing (`0x007CC060` has two callers, the command end and the choice): the claims stay until
    /// each attacker's command ends, and the ring is kept for them.
    #[test]
    fn the_targets_death_releases_nothing() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
        spot(&mut world, a, target, &|_| true).unwrap();
        world.get_mut(a).unwrap().current = Some(CommandData {
            kind: ATTACK,
            objects: vec![target],
            ..Default::default()
        });
        world.set_dead_for_test(target, true);
        sweep(&mut world);
        assert_eq!(
            world.melee.holders(target, 0).len(),
            1,
            "the attacker's command has not ended"
        );
        // The command's end is what releases.
        world.get_mut(a).unwrap().current = None;
        sweep(&mut world);
        assert!(world.melee.holders(target, 0).is_empty());
    }

    /// A claim lets go of the old place; a released place is reused; a find alone claims nothing.
    #[test]
    fn places_are_released_and_reused() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
        let b = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
        let first = spot(&mut world, a, target, &|_| true).unwrap();
        let again = spot(&mut world, a, target, &|_| true).unwrap();
        assert_eq!(first, again);
        let second = spot(&mut world, b, target, &|_| true).unwrap();
        assert_ne!(first, second);
        assert_eq!(world.melee.holders(target, 0).len(), 2);
        world.melee.release(a, Some(target));
        assert_eq!(world.melee.holders(target, 0).len(), 1);
        let found = melee_ring_spot(
            &mut crate::world::game::human_spaces(&mut world),
            a,
            target,
            false,
            &|_, _| Some(0.0),
        )
        .unwrap();
        assert_eq!(found, first);
        assert_eq!(world.melee.holders(target, 0).len(), 1);
        let c = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(spot(&mut world, c, target, &|_| true).unwrap(), first);
        world.melee.release(b, None);
        world.melee.release(c, None);
        assert!(world.melee.holders(target, 0).is_empty());
    }

    /// `attacker`'s command under way: an attack on `target`.
    fn attacking(world: &mut World, attacker: u32, target: u32) {
        world.get_mut(attacker).unwrap().current = Some(CommandData {
            kind: ATTACK,
            objects: vec![target],
            ..Default::default()
        });
    }

    /// `CCCreature::ReleaseMeleeRingClaim` (0x006A3610), run by `Commands::EndShared` (0x00746A65) at a command's end however
    /// it ends (here a clear): `MeleeRings::ReleaseClaim` (0x007CC060) lets the creature's places go on every ring of the
    /// command's target, and a later attacker is given the place it held.
    #[test]
    fn release_melee_ring_claim_0x006a3610_a_commands_end_frees_its_places_on_the_target() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
        let held = spot(&mut world, a, target, &|_| true).unwrap();
        attacking(&mut world, a, target);
        world.clear_all_commands(a);
        assert!(world.melee.holders(target, 0).is_empty());
        let next = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(spot(&mut world, next, target, &|_| true).unwrap(), held);
    }

    /// 0x006A3610 releases on every ring of the target (0x007CC060 loops the container, 0x007CC074..0x007CC0A7): a place held
    /// on a dragon's hand ring (ring 1) goes with the command's end too.
    #[test]
    fn release_melee_ring_claim_0x006a3610_frees_every_ring_of_the_target() {
        let mut world = World::default();
        let dragon = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        world.get_mut(dragon).unwrap().appearance = 1;
        world.get_mut(dragon).unwrap().creature.crust_nodes =
            vec![(40, Vec3::new(3.0, 0.0, 0.0)), (41, Vec3::new(-3.0, 0.0, 0.0))];
        let a = creature(&mut world, Vec3::new(8.0, 0.0, 0.0));
        let tables = Tables;
        let mut f = Functions::new(&mut world);
        f.data = Some(&tables);
        melee_ring_spot(&mut f, a, dragon, true, &|_, _| Some(0.0)).unwrap();
        assert_eq!(world.melee.holders(dragon, 1).len(), 1);
        attacking(&mut world, a, dragon);
        world.clear_all_commands(a);
        for ring in 0..3 {
            assert!(world.melee.holders(dragon, ring).is_empty(), "ring {ring}");
        }
    }

    /// 0x006A3633 passes the command's target's rings (+0xB44) alone: the creature's places on another target's ring stay
    /// held.
    #[test]
    fn release_melee_ring_claim_0x006a3610_leaves_other_targets_rings() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let other = creature(&mut world, Vec3::new(0.0, 20.0, 0.0));
        let a = creature(&mut world, Vec3::new(5.0, 10.0, 0.0));
        spot(&mut world, a, other, &|_| true).unwrap();
        spot(&mut world, a, target, &|_| true).unwrap();
        attacking(&mut world, a, target);
        world.clear_all_commands(a);
        assert!(world.melee.holders(target, 0).is_empty());
        assert_eq!(
            world
                .melee
                .holders(other, 0)
                .iter()
                .map(|(h, _)| *h)
                .collect::<Vec<_>>(),
            [a]
        );
    }

    /// 0x006A362D releases the ending creature's own id (this+4): another attacker's place on the same target stays held.
    #[test]
    fn release_melee_ring_claim_0x006a3610_leaves_other_attackers_places() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
        let b = creature(&mut world, Vec3::new(-5.0, 0.0, 0.0));
        spot(&mut world, a, target, &|_| true).unwrap();
        spot(&mut world, b, target, &|_| true).unwrap();
        attacking(&mut world, a, target);
        world.clear_all_commands(a);
        assert_eq!(
            world
                .melee
                .holders(target, 0)
                .iter()
                .map(|(h, _)| *h)
                .collect::<Vec<_>>(),
            [b]
        );
    }

    /// 0x006A3628: a command whose target finds no creature (a placeable, or an id no object has) releases nothing, and the
    /// end goes on: the creature's place on a creature's ring stays held.
    #[test]
    fn release_melee_ring_claim_0x006a3610_a_target_that_is_no_creature_releases_nothing() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let area = world.get(target).unwrap().area;
        let chest = world.add(ObjectType::Placeable, "p", "p", area, Vec3::new(0.0, 10.0, 0.0));
        let a = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
        spot(&mut world, a, target, &|_| true).unwrap();
        let missing = (1..u32::MAX).find(|id| world.get(*id).is_none()).unwrap();
        for nobody in [chest, missing] {
            attacking(&mut world, a, nobody);
            world.clear_all_commands(a);
            assert!(world.get(a).unwrap().current.is_none());
            assert_eq!(
                world
                    .melee
                    .holders(target, 0)
                    .iter()
                    .map(|(h, _)| *h)
                    .collect::<Vec<_>>(),
                [a]
            );
        }
    }

    /// No room: a ring where no point fits, or every run is held, gives none.
    #[test]
    fn no_room_gives_none() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(spot(&mut world, a, target, &|_| false), None);
        let mut held = 0;
        loop {
            let c = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
            if spot(&mut world, c, target, &|_| true).is_none() {
                break;
            }
            held += 1;
            assert!(held < 100);
        }
        // 40 places, 3 for a run and 4 of margin shared: 5 to 8 attackers.
        assert!((5..=8).contains(&held), "{held}");
    }

    /// The float just above `x`.
    fn float_above(x: f32) -> f32 {
        f32::from_bits(x.to_bits() + 1)
    }

    /// The float just below `x` (positive `x`).
    fn float_below(x: f32) -> f32 {
        f32::from_bits(x.to_bits() - 1)
    }

    /// `WithinBand` (0x007A3090): the distance is flat; places differing only in height are 0 apart (the z term is a zero
    /// squared, 0x007A30BD), so with a band of most 0 they are within it, and a 3-4 step in x and y with a height apart is 5.
    #[test]
    fn within_band_ignores_height() {
        let a = Vec3::new(1.0, 2.0, 0.0);
        assert!(within_band(a.xy(), Vec3::new(1.0, 2.0, 40.0).xy(), 0.0, 0.0));
        let b = Vec3::new(4.0, 6.0, -7.0);
        assert!(within_band(a.xy(), b.xy(), 5.0, 5.0));
        assert!(!within_band(a.xy(), b.xy(), 4.9, 0.0));
    }

    /// `WithinBand` (0x007A3090): the distance is the root of dx² + dy², 3 and 4 apart making 5, inside a band of exactly 5.
    #[test]
    fn within_band_distance_is_the_root_of_the_squares() {
        let (a, b) = (Vec2::new(1.0, 2.0), Vec2::new(4.0, 6.0));
        assert!(within_band(a, b, 5.0, 5.0));
        assert!(!within_band(a, b, 4.9, 0.0));
        assert!(!within_band(a, b, 6.0, 5.1));
    }

    /// `WithinBand` (0x007A3090): the top edge is most + 0.05 and holds; 1.25 is in a band of most 1.2 (1.2 as a float, plus
    /// the double 0.05, is a hair above 1.25), the float above it is not.
    #[test]
    fn within_band_top_edge_is_most_plus_slack() {
        let o = Vec2::ZERO;
        assert!(within_band(o, Vec2::new(1.25, 0.0), 1.2, 0.0));
        assert!(!within_band(o, Vec2::new(float_above(1.25), 0.0), 1.2, 0.0));
        assert!(!within_band(o, Vec2::new(1.26, 0.0), 1.2, 0.0));
    }

    /// `WithinBand` (0x007A3090): the slack is the double 0.05 (0x00AF70B0), not rounded to a float. With most 0, a distance
    /// of 0.05 as a float (a hair above the double) is out, the float below it in.
    #[test]
    fn within_band_slack_is_the_double_not_the_float() {
        let o = Vec2::ZERO;
        assert!(!within_band(o, Vec2::new(0.05, 0.0), 0.0, 0.0));
        assert!(within_band(o, Vec2::new(float_below(0.05), 0.0), 0.0, 0.0));
        assert!(!within_band(o, Vec2::new(0.0, 0.05), 0.0, 0.0));
    }

    /// `WithinBand` (0x007A3090): the bottom edge is least − 0.05 (in the double); with least 1, 0.95 as a float (below the
    /// edge) is out and the float above it in.
    #[test]
    fn within_band_bottom_edge_is_least_less_slack() {
        let o = Vec2::ZERO;
        assert!(!within_band(o, Vec2::new(0.95, 0.0), 2.0, 1.0));
        assert!(within_band(o, Vec2::new(float_above(0.95), 0.0), 2.0, 1.0));
        assert!(!within_band(o, Vec2::new(0.5, 0.0), 2.0, 1.0));
    }

    /// `WithinBand` (0x007A3090): a bottom edge below 0 is 0 (0x007A30E7), so a distance of 0 is in a band whose least is 0,
    /// 0.04 or negative.
    #[test]
    fn within_band_bottom_edge_is_clamped_to_zero() {
        let p = Vec2::new(3.0, -2.0);
        assert!(within_band(p, p, 1.0, 0.0));
        assert!(within_band(p, p, 1.0, 0.04));
        assert!(within_band(p, p, 1.0, -5.0));
        assert!(!within_band(p, p, 1.0, 0.2));
    }

    /// `WithinBand` (0x007A3090): a NaN least is not clamped (the unordered compare skips it, 0x007A30F0), so nothing is in.
    #[test]
    fn within_band_nan_least_holds_nothing() {
        let o = Vec2::ZERO;
        assert!(!within_band(o, o, 10.0, f32::NAN));
        assert!(!within_band(o, Vec2::new(1.0, 0.0), 10.0, f32::NAN));
    }

    /// `WithinBand` (0x007A3090): a NaN most holds nothing (the unordered FCOMPP at 0x007A3113 answers out).
    #[test]
    fn within_band_nan_most_holds_nothing() {
        let o = Vec2::ZERO;
        assert!(!within_band(o, o, f32::NAN, 0.0));
        assert!(!within_band(o, Vec2::new(1.0, 0.0), f32::NAN, 0.0));
    }

    /// `WithinBand` (0x007A3090): the two edges are tested apart and ANDed (0x007A3121); a least above most leaves the band
    /// empty, with no swap.
    #[test]
    fn within_band_inverted_band_is_empty() {
        let o = Vec2::ZERO;
        for d in [0.0, 1.0, 2.0, 3.0, 4.0] {
            assert!(!within_band(o, Vec2::new(d, 0.0), 1.0, 3.0), "{d}");
        }
    }

    /// `WithinBand` (0x007A3090): swapping the two places gives the same answer.
    #[test]
    fn within_band_is_symmetric() {
        let (a, b) = (Vec2::new(-1.5, 2.0), Vec2::new(0.5, 3.25));
        for (most, least) in [(1.0, 0.0), (3.0, 2.0), (2.5, 2.0), (2.0, 2.3)] {
            assert_eq!(
                within_band(a, b, most, least),
                within_band(b, a, most, least),
                "{most} {least}"
            );
        }
    }

    /// The move update's arrival (`0x007A9130`): `WithinBand` of the ring place with most 0 and least 0, the slack alone.
    #[test]
    fn on_place_is_the_slack_alone() {
        assert!(on_place(Vec2::new(1.0, 1.0), Vec2::new(1.0, 1.05)));
        assert!(!on_place(Vec2::new(1.0, 1.0), Vec2::new(1.0, 1.06)));
    }

    /// Reach: centres within both spaces, and the place within 1.2 + 0.05 of the attacker.
    #[test]
    fn reach_needs_the_place() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(1.5, 0.0, 0.0));
        let b = creature(&mut world, Vec3::new(2.0, 0.0, 0.0));
        let f = crate::world::game::human_spaces(&mut world);
        assert!(in_melee_reach(&f, a, target, Vec2::new(1.55, 0.0)));
        assert!(!in_melee_reach(&f, a, target, Vec2::new(-1.55, 0.0)));
        assert!(!in_melee_reach(&f, b, target, Vec2::new(2.0, 0.0)));
    }

    /// `InMeleeReach` (0x006A3D00): with the walker on its place, the centres at most both spaces (0.35 each) and
    /// `MELEE_REACH` apart, 1.9 m, are in reach; just beyond is not.
    #[test]
    fn in_melee_reach_is_both_spaces_and_the_reach_between_centres() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::ZERO);
        let near = creature(&mut world, Vec3::new(1.85, 0.0, 0.0));
        let far = creature(&mut world, Vec3::new(1.95, 0.0, 0.0));
        let f = crate::world::game::human_spaces(&mut world);
        let reach = 0.35 + 0.35 + crate::game::combat::attack::reach::MELEE_REACH;
        assert!(1.85 < reach && reach < 1.95);
        assert!(in_melee_reach(&f, near, target, Vec2::new(1.85, 0.0)));
        assert!(!in_melee_reach(&f, far, target, Vec2::new(1.95, 0.0)));
    }

    /// `InMeleeReach` (0x006A3D00, dz squared at 0x006A3D5C): the centres' distance is 3D, so height counts.
    #[test]
    fn in_melee_reach_measures_the_centres_in_three_dimensions() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::ZERO);
        let low = creature(&mut world, Vec3::new(0.0, 0.0, 1.85));
        let high = creature(&mut world, Vec3::new(0.0, 0.0, 1.95));
        let f = crate::world::game::human_spaces(&mut world);
        assert!(in_melee_reach(&f, low, target, Vec2::ZERO));
        assert!(
            !in_melee_reach(&f, high, target, Vec2::ZERO),
            "straight above, but beyond the reach"
        );
    }

    /// `InMeleeReach` (0x006A3D00, `PersonalSpaces(walker, this)` at 0x006A3D16): the reach adds both spaces, the walker's
    /// and the target's.
    #[test]
    fn in_melee_reach_adds_the_walkers_and_the_targets_spaces() {
        /// Fixture: apr_base row 9's `PerSpace` 0.75, every other row's 0.35.
        const LARGE: crate::test_support::Tables = crate::test_support::Tables {
            floats: &[
                (crate::TABLE_APPEARANCE, "PerSpace", 9, 0.75),
                (crate::TABLE_APPEARANCE, "PerSpace", crate::test_support::ANY, 0.35),
            ],
            ..crate::test_support::Tables::NONE
        };
        // 0.35 + 0.35 + 1.2 = 1.9 short of 2.2; with either at 0.75, 2.3 past it.
        let mut world = World::default();
        let target = creature(&mut world, Vec3::ZERO);
        let walker = creature(&mut world, Vec3::new(2.2, 0.0, 0.0));
        let place = Vec2::new(2.2, 0.0);
        {
            let mut f = Functions::new(&mut world);
            f.data = Some(&LARGE);
            assert!(!in_melee_reach(&f, walker, target, place));
        }
        world.get_mut(target).unwrap().appearance = 9;
        {
            let mut f = Functions::new(&mut world);
            f.data = Some(&LARGE);
            assert!(in_melee_reach(&f, walker, target, place), "the target's larger space");
        }
        world.get_mut(target).unwrap().appearance = 0;
        world.get_mut(walker).unwrap().appearance = 9;
        let mut f = Functions::new(&mut world);
        f.data = Some(&LARGE);
        assert!(in_melee_reach(&f, walker, target, place), "the walker's larger space");
    }

    /// `InMeleeReach` (0x006A3D00, `WithinBand` 0x007A3090 at 0x006A3D96, most `MELEE_REACH`, least 0): in reach of the
    /// target, the walker must also be within 1.2 + 0.05 of its place.
    #[test]
    fn in_melee_reach_needs_the_walker_within_the_band_of_its_place() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::ZERO);
        let walker = creature(&mut world, Vec3::new(1.5, 0.0, 0.0));
        let f = crate::world::game::human_spaces(&mut world);
        assert!(in_melee_reach(&f, walker, target, Vec2::new(1.5, 1.2)));
        assert!(
            !in_melee_reach(&f, walker, target, Vec2::new(1.5, 1.3)),
            "off its place"
        );
    }

    /// `InMeleeReach` (0x006A3D00): the band is flat (`WithinBand` 0x007A3090 zeroes z, 0x007A30BD), so a walker above its
    /// place by more than the band is still on it.
    #[test]
    fn in_melee_reach_takes_the_band_on_the_ground() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::ZERO);
        // Centres sqrt(1 + 1) = 1.41, in reach; 3D to the place sqrt(1.44 + 1) = 1.56, flat 1.2.
        let walker = creature(&mut world, Vec3::new(1.0, 0.0, 1.0));
        let f = crate::world::game::human_spaces(&mut world);
        assert!(in_melee_reach(&f, walker, target, Vec2::new(1.0, 1.2)));
    }

    /// `InMeleeReach` (0x006A3D00, FCOMPP and C0 at 0x006A3D80): an unordered (NaN) distance is not in reach.
    #[test]
    fn in_melee_reach_is_false_for_a_nan_distance() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::ZERO);
        let walker = creature(&mut world, Vec3::new(f32::NAN, 0.0, 0.0));
        let f = crate::world::game::human_spaces(&mut world);
        assert!(!in_melee_reach(&f, walker, target, Vec2::ZERO));
    }

    /// A perceived body standing on a place keeps an attacker off it, and takes a claim there away
    /// while the claimant stays the ring's.
    #[test]
    fn a_body_holds_its_places() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let first = creature(&mut world, Vec3::new(-5.0, 0.0, 0.0));
        let held = spot(&mut world, first, target, &|_| true).unwrap();
        // A creature the target perceives, standing on the north place.
        let body = creature(&mut world, Vec3::new(0.0, 1.9, 0.0));
        let on_first = creature(&mut world, Vec3::new(held.x, held.y, 0.0));
        world
            .get_mut(target)
            .unwrap()
            .creature
            .perception
            .replace([body, on_first]);
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        // Another comes from the north: its own bearing's place is the body's, so it stands away.
        let a = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
        let got = spot(&mut world, a, target, &|_| true).unwrap();
        assert!(apart(got, Vec2::new(0.0, 1.9)) >= 0.7, "{got:?}");
        // The first's claim was taken by the body on its place, and it is still a claimant; a third
        // coming from the same side is kept off the body's places too.
        assert!(world.melee.holders(target, 0).iter().any(|(h, _)| *h == first));
        let b = creature(&mut world, Vec3::new(-5.0, 0.0, 0.0));
        let got = spot(&mut world, b, target, &|_| true).unwrap();
        assert!(apart(got, held) >= 0.7, "{got:?} {held:?}");
        // A body far off covers nothing; one no longer perceived keeps its places until perception lets it go
        // (`ClearBody` 0x007CBBF0 for that id alone).
        let far = creature(&mut world, Vec3::new(30.0, 30.0, 0.0));
        world.get_mut(target).unwrap().creature.perception.replace([far]);
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        let ring = &world.melee.by_target.get(&target).unwrap()[0];
        assert!(!ring.body.contains(&far) && ring.body.contains(&body));
        clear_body(&mut world, target, body);
        clear_body(&mut world, target, on_first);
        let ring = &world.melee.by_target.get(&target).unwrap()[0];
        assert!(ring.body.iter().all(|b| *b == OBJECT_INVALID));
    }

    /// The standing rule (0x007A9130): 1,000 ms of updates under 300 ms in which the update's own step was under 2 cm when the
    /// combat state and the byte +0xCFC are both set, twice that otherwise (0x007A9812-0x007A9830).
    #[test]
    fn standing_fails_past_a_second() {
        let limit = |quick: bool| {
            let mut s = Stall::default();
            assert!(!s.stood(Vec2::new(0.0, 0.0), 16.0, quick, 3));
            let mut ms = 0.0;
            while !s.stood(Vec2::new(0.005, 0.0), 100.0, quick, 3) {
                ms += 100.0;
                assert!(ms < 5000.0);
            }
            ms
        };
        let (quick, slow) = (limit(true), limit(false));
        assert_eq!(slow, 2.0 * quick);
    }

    /// The test is each update's own step (vector 2 is the place of the update before, 0x007A9530), not the distance from where
    /// the walker last moved 2 cm: a walker pinned and jittering by 2 cm or more a step is not standing, and one that creeps
    /// 1 cm a step is, however far it has gone in all.
    #[test]
    fn the_standing_test_is_each_updates_own_step() {
        let mut s = Stall::default();
        // Jitter of 3 cm each way: every update's step is over 2 cm, so the count never runs.
        for i in 0..100 {
            let x = if i % 2 == 0 { 0.0 } else { 0.03 };
            assert!(!s.stood(Vec2::new(x, 0.0), 100.0, true, 3));
        }
        // Creeping 1 cm a step goes 1 m in a hundred updates and still stands: 1,000 ms in.
        let mut s = Stall::default();
        assert!(!s.stood(Vec2::new(0.0, 0.0), 100.0, true, 3));
        let mut failed_at = None;
        for i in 1..=100 {
            if s.stood(Vec2::new(0.01 * i as f32, 0.0), 100.0, true, 3) {
                failed_at = Some(i);
                break;
            }
        }
        assert_eq!(failed_at, Some(11));
    }

    /// A step of 2 cm zeroes the count; an update of 300 ms or more adds nothing; a restart zeroes it.
    #[test]
    fn a_step_or_a_restart_zeroes_the_count() {
        let mut s = Stall::default();
        assert!(!s.stood(Vec2::new(0.0, 0.0), 100.0, true, 3));
        for _ in 0..9 {
            assert!(!s.stood(Vec2::new(0.0, 0.0), 100.0, true, 3));
        }
        assert!(!s.stood(Vec2::new(0.03, 0.0), 100.0, true, 3));
        for _ in 0..10 {
            assert!(!s.stood(Vec2::new(0.03, 0.0), 100.0, true, 3));
        }
        s.restart();
        for _ in 0..10 {
            assert!(!s.stood(Vec2::new(0.03, 0.0), 100.0, true, 3));
        }
        assert!(!s.stood(Vec2::new(0.03, 0.0), 400.0, true, 3));
        assert!(s.stood(Vec2::new(0.03, 0.0), 100.0, true, 3));
    }

    /// The count counts only once armed (flag 8, set by a step of 2 cm or by a search with the goal chosen): a walker whose first
    /// update is the place the vector held does not stand its way to a failure before then.
    #[test]
    fn the_count_is_armed_by_a_step_or_a_search() {
        let mut s = Stall {
            previous: Some(Vec2::new(0.0, 0.0)),
            ..Stall::default()
        };
        for _ in 0..50 {
            assert!(!s.stood(Vec2::new(0.0, 0.0), 100.0, true, 3));
        }
        s.restart();
        let mut failed = false;
        for _ in 0..11 {
            failed |= s.stood(Vec2::new(0.0, 0.0), 100.0, true, 3);
        }
        assert!(failed);
    }

    /// `MoveUpdate` 0x007A9130 at 0x007A9460: a search answering 4 makes the creature's place vector 2, so the next walk
    /// part's step is measured from it. A walker still there counts at once; one 2 cm or more away starts the count again.
    #[test]
    fn move_update_0x007a9130_an_answer_4_makes_the_place_vector_2() {
        let here = Vec2::new(1.0, 1.0);
        let mut s = Stall::default();
        s.restart();
        s.placed(here);
        for _ in 0..3 {
            assert!(!s.stood(here, 299.0, true, 4));
        }
        assert!(s.stood(here, 299.0, true, 4));
        let mut s = Stall::default();
        s.restart();
        s.placed(here);
        let away = Vec2::new(1.03, 1.0);
        for _ in 0..4 {
            assert!(!s.stood(away, 299.0, true, 4));
        }
        assert!(s.stood(away, 299.0, true, 4));
    }

    /// 0x007A97DA: at AI levels 0 and 1 the counter is skipped, so such an approach never fails for standing.
    #[test]
    fn standing_is_not_counted_at_levels_0_and_1() {
        for level in [0, 1] {
            let mut s = Stall::default();
            for _ in 0..100 {
                assert!(!s.stood(Vec2::new(0.0, 0.0), 100.0, false, level));
            }
        }
        let mut s = Stall::default();
        let mut failed = false;
        for _ in 0..100 {
            failed |= s.stood(Vec2::new(0.0, 0.0), 100.0, false, 2);
        }
        assert!(failed);
    }

    /// The sweep lets go of a holder that no longer attacks the ring's owner, or is dead.
    #[test]
    fn the_sweep_releases_the_idle() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
        let b = creature(&mut world, Vec3::new(5.0, 0.0, 0.0));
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
        assert_eq!(world.melee.holders(target, 0).len(), 2);
        world.set_dead_for_test(a, true);
        world.get_mut(b).unwrap().current = None;
        sweep(&mut world);
        assert!(world.melee.holders(target, 0).is_empty());
    }

    /// The angles are from the owner's facing: a perceived attacker straight ahead is in the front arc
    /// whichever way the owner faces, and is at its back left (225 +- 35) only when the owner has
    /// turned away from it.
    #[test]
    fn ring_angles_are_from_the_facing() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
        // It walks to its place, where the owner perceives it standing.
        let held = spot(&mut world, a, target, &|_| true).unwrap();
        world.get_mut(a).unwrap().position = Vec3::new(held.x, held.y, 0.0);
        world.get_mut(target).unwrap().creature.perception.replace([a]);
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        let front = |w: &World| creatures_in_ring(w, target, -45.0, 45.0, false, 0).len();
        let back_left = |w: &World| creatures_in_ring(w, target, 225.0 - 35.0, 225.0 + 35.0, false, 0).len();
        // Facing 0 is +Y (the ring code's own reading of the facing).
        world.get_mut(target).unwrap().set_facing(0.0);
        assert_eq!((front(&world), back_left(&world)), (1, 0));
        // Turned 135 degrees: the attacker is now 135 from the front the other way.
        world.get_mut(target).unwrap().set_facing(135.0);
        assert_eq!(front(&world), 0);
        let turned = (world.get(target).unwrap().facing(), back_left(&world));
        assert_eq!(
            turned.1 + creatures_in_ring(&world, target, 90.0, 180.0, false, 0).len(),
            1
        );
    }

    /// `MeleeRing::GetBodiesInArc` (0x007CC4F0) over ring 0 of an owner facing +Y (so the arc's degrees are the places'
    /// bearings), the ring's perceived bodies at the places given; `marks` sets anything more on the ring first.
    fn bodies_in_arc(bodies: &[(usize, u32)], marks: fn(&mut Ring), start: f32, end: f32) -> Vec<u32> {
        let mut world = World::default();
        let owner = creature(&mut world, Vec3::ZERO);
        world.get_mut(owner).unwrap().orientation = Vec3::Y;
        let mut ring = Ring::default();
        for &(p, who) in bodies {
            ring.body[p] = who;
        }
        marks(&mut ring);
        world.melee.by_target.insert(owner, vec![ring]);
        creatures_in_ring(&world, owner, start, end, false, 0)
    }

    /// 0x007CC4FA, 0x007CC506 (`WrapAngle` 0x007CAD20): both ends are wrapped first, so 405 to 414 and -315 to -306 are place 5's
    /// 45 to 54; the range is closed at 360, so 0 to 360 is the whole ring, place 0 and place 39 both.
    #[test]
    fn get_bodies_in_arc_0x007cc4f0_wraps_both_ends_first() {
        let none = |_: &mut Ring| {};
        assert_eq!(bodies_in_arc(&[(5, 1)], none, 405.0, 414.0), [1]);
        assert_eq!(bodies_in_arc(&[(5, 1)], none, -315.0, -306.0), [1]);
        assert_eq!(bodies_in_arc(&[(0, 1), (39, 2)], none, 0.0, FULL_TURN), [1, 2]);
    }

    /// 0x007CC515 (`FloorToPlace` 0x007CAE30): the walk starts at the place the start lies in, so a start of 53, near the end
    /// of place 5 (45 to 54), lists place 5's body.
    #[test]
    fn get_bodies_in_arc_0x007cc4f0_starts_at_the_place_the_start_is_in() {
        assert_eq!(bodies_in_arc(&[(5, 1), (6, 2)], |_| {}, 53.0, 55.0), [1]);
    }

    /// 0x007CC530..0x007CC53E: the count is `CeilToPlace` (0x007CAE80) of the arc's length, not the place of the end: 45 to 46
    /// is one place, 45 to 54.5 two, 53 to 56 (a length of 3) one only, though 56 is in place 6; equal ends walk none.
    #[test]
    fn get_bodies_in_arc_0x007cc4f0_walks_the_arcs_length_ceiled_to_places() {
        let ring = [(5, 1), (6, 2)];
        let none = |_: &mut Ring| {};
        assert_eq!(bodies_in_arc(&ring, none, 45.0, 46.0), [1]);
        assert_eq!(bodies_in_arc(&ring, none, 45.0, 54.5), [1, 2]);
        assert_eq!(bodies_in_arc(&ring, none, 53.0, 56.0), [1]);
        assert!(bodies_in_arc(&ring, none, 50.0, 50.0).is_empty());
    }

    /// `ArcLength` (0x007CAD50) and `WrapPlaceIndex` (0x007CAFF0 at 0x007CC553): 355 to 10 is (360 - 355) + 10 = 15 degrees, two
    /// places from 39, so 39 and then 40 wrapped to 0; place 1 is past it.
    #[test]
    fn get_bodies_in_arc_0x007cc4f0_goes_round_through_place_0() {
        assert_eq!(bodies_in_arc(&[(39, 1), (0, 2), (1, 3)], |_| {}, 355.0, 10.0), [1, 2]);
    }

    /// 0x007CC56F (a body of -1 skipped), 0x007CC57F..0x007CC590 (`VectorIndexOf` then `push_back`): a body on places 3, 5 and 7
    /// is listed once, where first met, a place with none adds nothing, and the list is in the order met, not by id.
    #[test]
    fn get_bodies_in_arc_0x007cc4f0_lists_each_body_once_in_the_order_met() {
        let ring = [(3, 9), (5, 9), (6, 2), (7, 9)];
        assert_eq!(bodies_in_arc(&ring, |_| {}, 27.0, 72.0), [9, 2]);
    }

    /// 0x007CC56C reads the body (+0x0C) alone: a creature holding place 5's claim (+0x18) and place 6's margin (+0x1C) is no
    /// body there and is not listed; the body perceived on its claimed place is.
    #[test]
    fn get_bodies_in_arc_0x007cc4f0_reads_the_body_marks_not_the_claims() {
        let claimed = |r: &mut Ring| {
            r.claim[5] = 4;
            r.margin[6] = 4;
        };
        assert!(bodies_in_arc(&[], claimed, 45.0, 63.0).is_empty());
        assert_eq!(bodies_in_arc(&[(5, 1)], claimed, 45.0, 63.0), [1]);
    }

    /// The ring answers with the creatures its owner perceives standing on it, whether or not they attack (0x007CC4F0 reads
    /// the places' body marks, not their claims); the whole ring is 0 to 359.99 (combat_h.nss), equal ends no place, a ring
    /// that does not exist nobody, and each body once however many places it covers. The bodies come from `RefreshMeleeRing`'s
    /// walk of the perceived set (0x006AC8F8 a first id, 0x006AC90A not the owner's own, 0x006AC91E a creature, 0x006AC971 the
    /// next).
    #[test]
    fn the_ring_lists_the_perceived_bodies_on_it_each_once() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let attacker = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
        spot(&mut world, attacker, target, &|_| true).unwrap();
        // A bystander the target perceives, on its south side, claiming nothing.
        let bystander = creature(&mut world, Vec3::new(0.0, -1.9, 0.0));
        world.get_mut(target).unwrap().creature.perception.replace([bystander]);
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        assert_eq!(creatures_in_ring(&world, target, 0.0, 359.99, false, 0), [bystander]);
        assert!(creatures_in_ring(&world, target, 10.0, 10.0, false, 0).is_empty());
        assert!(creatures_in_ring(&world, target, 0.0, 359.99, false, 3).is_empty());
    }

    /// A creature facing +Y (a facing bearing of 0) whose rings are `rings`, each ring the bodies standing on the places given.
    fn bodies_owner(world: &mut World, rings: &[&[(usize, u32)]]) -> u32 {
        let owner = creature(world, Vec3::ZERO);
        world.get_mut(owner).unwrap().orientation = Vec3::Y;
        let built = rings
            .iter()
            .map(|bodies| {
                let mut ring = Ring::default();
                for &(place, body) in *bodies {
                    ring.body[place] = body;
                }
                ring
            })
            .collect();
        world.melee.by_target.insert(owner, built);
        owner
    }

    /// 0x007CC6E6 JZ 0x007CC71F: an owner whose container holds no ring gets nobody, whether it was never given rings or has
    /// an empty container.
    #[test]
    fn melee_rings_get_bodies_in_arc_0x007cc6e0_an_owner_with_no_rings_gets_nobody() {
        let mut world = World::default();
        let none = creature(&mut world, Vec3::ZERO);
        assert!(creatures_in_ring(&world, none, 0.0, 359.99, false, 0).is_empty());
        let empty = bodies_owner(&mut world, &[]);
        assert!(creatures_in_ring(&world, empty, 0.0, 359.99, false, 0).is_empty());
    }

    /// 0x007CC6F7 CMP, JNC 0x007CC71E: an index at or past the container's count gets nobody; the last ring within it is asked.
    #[test]
    fn melee_rings_get_bodies_in_arc_0x007cc6e0_an_index_past_the_count_gets_nobody() {
        let mut world = World::default();
        let owner = bodies_owner(&mut world, &[&[(0, 101)], &[(0, 102)]]);
        assert_eq!(creatures_in_ring(&world, owner, 0.0, 359.99, false, 1), [102]);
        assert!(creatures_in_ring(&world, owner, 0.0, 359.99, false, 2).is_empty());
        assert!(creatures_in_ring(&world, owner, 0.0, 359.99, false, 9).is_empty());
    }

    /// 0x007CC6F9 `JNC`: the compare is unsigned, so a negative index reads as a huge count and gets nobody, not ring 0 or the
    /// last.
    #[test]
    fn melee_rings_get_bodies_in_arc_0x007cc6e0_a_negative_index_gets_nobody() {
        let mut world = World::default();
        let owner = bodies_owner(&mut world, &[&[(0, 101)], &[(0, 102)]]);
        for index in [-1, -2, i32::MIN] {
            assert!(
                creatures_in_ring(&world, owner, 0.0, 359.99, false, index).is_empty(),
                "{index}"
            );
        }
    }

    /// 0x007CC6FB..0x007CC719: ring [index] alone is asked, with the caller's ends: ring 0 lists its body and ring 1 its own,
    /// and ring 1's body on place 10 is in its arc 80 to 100 and not in 0 to 9, while ring 0's in that arc has none.
    #[test]
    fn melee_rings_get_bodies_in_arc_0x007cc6e0_asks_the_indexed_ring_only_with_the_ends_given() {
        let mut world = World::default();
        let owner = bodies_owner(&mut world, &[&[(0, 101)], &[(0, 102), (10, 103)]]);
        assert_eq!(creatures_in_ring(&world, owner, 0.0, 9.0, false, 0), [101]);
        assert_eq!(creatures_in_ring(&world, owner, 0.0, 9.0, false, 1), [102]);
        assert_eq!(creatures_in_ring(&world, owner, 80.0, 100.0, false, 1), [103]);
        assert!(creatures_in_ring(&world, owner, 80.0, 100.0, false, 0).is_empty());
    }

    /// apr_base rows 1 (a dragon: wholly disabled ring 0) and 2 (a broodmother's arc 75 to -67), and
    /// `meleering1`, `2` (tables 125, 126) rows for the dragon: CrustID 40 and 41, `Radius` 0.3, the arcs
    /// the data has (180..270 and 90..180); table 127 is missing, 128 has no row.
    struct Tables;

    impl crate::world::game::Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (125, "CrustID", 1) => Some(40),
                (126, "CrustID", 1) => Some(41),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            let v = match (table, column, row) {
                (2, "PerSpace", 1) => 3.0,
                (2, "MeleeRingDisabledEnd", 1) => 360.0,
                (2, "PerSpace", 3) => 3.0,
                (2, "MeleeRingDisabledEnd", 3) => 360.0,
                (2, "PerSpace", 2) => 1.8,
                (2, "MeleeRingDisabledStart", 2) => 75.0,
                (2, "MeleeRingDisabledEnd", 2) => -67.0,
                (125, "Radius", 1) => 0.3,
                (125, "MeleeRingDisabledStart", 1) => 180.0,
                (125, "MeleeRingDisabledEnd", 1) => 270.0,
                (126, "Radius", 1) => 0.3,
                (126, "MeleeRingDisabledStart", 1) => 90.0,
                (126, "MeleeRingDisabledEnd", 1) => 180.0,
                // Every other appearance a human's.
                (2, "PerSpace", _) => 0.35,
                _ => return None,
            };
            Some(v)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            matches!(table, 125 | 126 | 128).then_some(1)
        }
    }

    fn bearing_of(point: Vec2, centre: Vec2) -> f32 {
        bearing(point.x - centre.x, point.y - centre.y)
    }

    /// Rings 1 to 9 from the tables (a table missing is skipped, a row missing ends them), each centred on the
    /// first crust node of its id, the creature's position where it has none.
    #[test]
    fn rings_come_from_the_tables_and_nodes() {
        let mut world = World::default();
        let dragon = creature(&mut world, Vec3::new(10.0, 20.0, 0.0));
        world.get_mut(dragon).unwrap().appearance = 1;
        let plain = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let tables = Tables;
        let mut f = Functions::new(&mut world);
        f.data = Some(&tables);
        assert_eq!(ring_geoms(&f, plain).len(), 1);
        let geoms = ring_geoms(&f, dragon);
        assert_eq!(geoms.len(), 3);
        // No node placed yet: the creature's position; radius Radius + 1.2 + 0.1.
        assert_eq!(geoms[1].centre, Vec3::new(10.0, 20.0, 0.0));
        assert!((geoms[1].radius - 1.6).abs() < 1e-5 && (geoms[0].radius - 4.3).abs() < 1e-5);
        world.get_mut(dragon).unwrap().creature.crust_nodes =
            vec![(41, Vec3::new(12.0, 21.0, 1.0)), (40, Vec3::new(8.0, 19.0, 1.0))];
        let mut f = Functions::new(&mut world);
        f.data = Some(&tables);
        let geoms = ring_geoms(&f, dragon);
        assert_eq!(geoms[1].centre, Vec3::new(8.0, 19.0, 1.0));
        assert_eq!(geoms[2].centre, Vec3::new(12.0, 21.0, 1.0));
    }

    /// `MeleeRing::ArcLength` 0x007CAD50: an end above the start is `end - start` as a float (0x007CAD5C, 0x007CAD60).
    #[test]
    fn arc_length_is_end_less_start_when_the_end_is_above() {
        assert_eq!(arc_length(90.0, 180.0), 90.0);
        assert_eq!(arc_length(0.0, 359.99), 359.99);
        assert_eq!(arc_length(0.25, 9.5), 9.25);
    }

    /// 0x007CAD68: the compare's equal bit takes the `end - start` answer too, so equal ends are no arc, not a whole turn.
    #[test]
    fn arc_length_of_equal_ends_is_nothing() {
        assert_eq!(arc_length(10.0, 10.0), 0.0);
        assert_eq!(arc_length(0.0, 0.0), 0.0);
        assert_eq!(arc_length(FULL_TURN, FULL_TURN), 0.0);
    }

    /// 0x007CAD6D..0x007CAD79: an end below the start goes round through 360, `(360 - start) + end`, the sum kept on the x87
    /// stack and rounded to a float once: 360 less 2^-20 is not a float (it would round to 360), yet the arc to -359 is 1 less 2^-20.
    #[test]
    fn arc_length_goes_round_through_360_when_the_end_is_below() {
        assert_eq!(arc_length(350.0, 10.0), 20.0);
        assert_eq!(arc_length(10.0, 0.0), 350.0);
        assert_eq!(arc_length(FULL_TURN, 0.0), 0.0);
        let tiny = 1.0 / 1_048_576.0;
        assert_eq!(arc_length(tiny, -359.0), 1.0 - tiny);
    }

    /// The ends are taken as they are, not wrapped or clamped: 0 to 360 is a whole turn (what `NearestUsableRing` 0x007CC25E and
    /// `Claim` 0x007CC2DA read as not below 360), and ends outside 0 to 360 are differenced where they stand.
    #[test]
    fn arc_length_does_not_wrap_its_ends() {
        assert_eq!(arc_length(0.0, FULL_TURN), FULL_TURN);
        assert_eq!(arc_length(-67.0, 75.0), 142.0);
        assert_eq!(arc_length(75.0, -67.0), 218.0);
        assert_eq!(arc_length(0.0, 720.0), 720.0);
        assert_eq!(arc_length(-10.0, -370.0), 0.0);
    }

    /// 0x007CAD6B: an unordered compare jumps to the `end - start` answer, so either end not a number is an arc not a number.
    #[test]
    fn arc_length_of_an_end_not_a_number_is_not_a_number() {
        assert!(arc_length(f32::NAN, 10.0).is_nan());
        assert!(arc_length(10.0, f32::NAN).is_nan());
    }

    /// `NearestUsableRing` (0x007CC259..0x007CC269) takes a ring only while its disabled arc is below 360: a dragon's ring 0,
    /// disabled 0 to 360, is passed over for its hand rings though it is nearer; a broodmother's arc of 75 to -67 goes round
    /// to 218 and leaves its ring 0 usable.
    #[test]
    fn a_ring_disabled_a_whole_turn_is_not_usable_but_a_wrapped_arc_is() {
        let mut world = World::default();
        let dragon = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        world.get_mut(dragon).unwrap().appearance = 1;
        world.get_mut(dragon).unwrap().creature.crust_nodes =
            vec![(40, Vec3::new(3.0, 0.0, 0.0)), (41, Vec3::new(-3.0, 0.0, 0.0))];
        let mother = creature(&mut world, Vec3::new(50.0, 0.0, 0.0));
        world.get_mut(mother).unwrap().appearance = 2;
        let tables = Tables;
        let mut f = Functions::new(&mut world);
        f.data = Some(&tables);
        // From (0, 10) ring 0 would be nearest (10 - 4.3); the hands are equally far and the lower, ring 1, wins.
        let (centre, _) = nearest_usable_ring(&f, dragon, Vec3::new(0.0, 10.0, 0.0)).unwrap();
        assert_eq!(centre, Vec3::new(3.0, 0.0, 0.0));
        let (centre, _) = nearest_usable_ring(&f, mother, Vec3::new(50.0, 10.0, 0.0)).unwrap();
        assert_eq!(centre, Vec3::new(50.0, 0.0, 0.0));
    }

    /// Appearance row 7: ring 0 of `PerSpace` 0.5 disabled from `start` to `end`, and where `ring1`, ring 1 (`meleering1`, node
    /// 40) of `Radius` 0.5, the same radius, disabled nowhere (0 to 0).
    struct ArcTables {
        start: f32,
        end: f32,
        ring1: bool,
    }

    impl crate::world::game::Data for ArcTables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (self.ring1 && (table, column, row) == (TABLE_MELEERING + 1, "CrustID", 7)).then_some(40)
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            if row != 7 {
                return None;
            }
            match (table, column) {
                (TABLE_APPEARANCE, "PerSpace") => Some(0.5),
                (TABLE_APPEARANCE, "MeleeRingDisabledStart") => Some(self.start),
                (TABLE_APPEARANCE, "MeleeRingDisabledEnd") => Some(self.end),
                (t, "Radius") if self.ring1 && t == TABLE_MELEERING + 1 => Some(0.5),
                (t, "MeleeRingDisabledStart" | "MeleeRingDisabledEnd") if self.ring1 && t == TABLE_MELEERING + 1 => {
                    Some(0.0)
                }
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (self.ring1 && table == TABLE_MELEERING + 1).then_some(8)
        }
    }

    /// The centre `NearestUsableRing` (0x007CC1A0) answers from `from` for a creature of [`ArcTables`] standing at `at`, its
    /// ring 1 on `node`; and the creature's slot 29 point (`GetStrikePoint` 0x006A4EA0) from there.
    fn usable_centre(tables: ArcTables, at: Vec3, node: Vec3, from: Vec3) -> (Option<Vec3>, Vec3) {
        let mut world = World::default();
        let t = creature(&mut world, at);
        world.get_mut(t).unwrap().appearance = 7;
        world.get_mut(t).unwrap().creature.crust_nodes = vec![(40, node)];
        let mut f = Functions::new(&mut world);
        f.data = Some(&tables);
        (
            nearest_usable_ring(&f, t, from).map(|(c, _)| c),
            striking_point(&f, t, from),
        )
    }

    /// 0x007CC25E..0x007CC269: ring 0, nearest by key (0.2 against about 8.4), is passed over when its disabled arc is a whole
    /// turn (0 to 360, not below the 360.0 at 0x00AF2670), and the next by key, ring 1, answered; disabled 0 to 350 it is taken.
    #[test]
    fn nearest_usable_ring_0x007cc1a0_passes_over_a_ring_closed_all_round() {
        let (origin, node, from) = (Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0));
        let closed = ArcTables {
            start: 0.0,
            end: FULL_TURN,
            ring1: true,
        };
        assert_eq!(usable_centre(closed, origin, node, from).0, Some(node));
        let open = ArcTables {
            start: 0.0,
            end: 350.0,
            ring1: true,
        };
        assert_eq!(usable_centre(open, origin, node, from).0, Some(origin));
    }

    /// `ArcLength` (0x007CAD64..0x007CAD75) from 0x007CC259: an arc whose end is below its start goes round, 350 to 340 is
    /// (360 - 350) + 340 = 350, under a turn, so ring 0 is usable and, nearest, answered (not the plain 340 - 350 difference
    /// read as closed or open by its sign).
    #[test]
    fn nearest_usable_ring_0x007cc1a0_measures_a_wrapped_arc_round_through_360() {
        let (origin, node, from) = (Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0));
        let wrapped = ArcTables {
            start: 350.0,
            end: 340.0,
            ring1: true,
        };
        assert_eq!(usable_centre(wrapped, origin, node, from).0, Some(origin));
    }

    /// 0x007CC266 `TEST AH, 0x1`: an arc not a number compares unordered, which sets C0 as "below" does, so the ring is usable.
    #[test]
    fn nearest_usable_ring_0x007cc1a0_takes_a_ring_whose_arc_is_not_a_number() {
        let (origin, node, from) = (Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0));
        let nan = ArcTables {
            start: f32::NAN,
            end: FULL_TURN,
            ring1: true,
        };
        assert_eq!(usable_centre(nan, origin, node, from).0, Some(origin));
    }

    /// Keys built in ring order (0x007CBCF2) and sorted keeping equal ones in it: two rings of one radius, both 2 m from the
    /// point, answer ring 0, wherever it stands: the creature's own centre whether it is the one at 0 or the one at 4.
    #[test]
    fn nearest_usable_ring_0x007cc1a0_answers_the_lower_ring_of_equal_keys() {
        let from = Vec3::new(2.0, 0.0, 0.0);
        let (a, b) = (Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0));
        let open = || ArcTables {
            start: 0.0,
            end: 0.0,
            ring1: true,
        };
        assert_eq!(usable_centre(open(), a, b, from).0, Some(a));
        assert_eq!(usable_centre(open(), b, a, from).0, Some(b));
    }

    /// 0x007CC27D..0x007CC286: with every ring closed (here the only one, 0 to 360) the answer is null, and the creature's slot
    /// 29 point (`GetStrikePoint` 0x006A4EA0) falls back to its own position, not the point asked from.
    #[test]
    fn nearest_usable_ring_0x007cc1a0_answers_none_with_no_usable_ring() {
        let at = Vec3::new(3.0, 4.0, 0.0);
        let from = Vec3::new(0.0, 0.0, 0.0);
        let closed = ArcTables {
            start: 0.0,
            end: FULL_TURN,
            ring1: false,
        };
        assert_eq!(usable_centre(closed, at, Vec3::ZERO, from), (None, at));
    }

    /// Appearance row 7: ring 0 of `PerSpace` 0.5 (radius 1.8), ring 1 (`meleering1`, node 40) of `Radius` 3.0 (radius 4.3)
    /// and ring 2 (`meleering2`, node 41) of `Radius` 0.5 (radius 1.8), none disabled.
    struct EdgeTables;

    impl crate::world::game::Data for EdgeTables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (125, "CrustID", 7) => Some(40),
                (126, "CrustID", 7) => Some(41),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (2, "PerSpace", 7) => Some(0.5),
                (125, "Radius", 7) => Some(3.0),
                (126, "Radius", 7) => Some(0.5),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            matches!(table, 125 | 126).then_some(8)
        }
    }

    /// The ring `NearestUsableRing` (0x007CC1A0) takes from `from` by the keys `MeleeRings::BuildEdgeDistanceKeys` (0x007CBCA0)
    /// builds, for a creature of [`EdgeTables`] standing far off (its ring 0 out of the running) with rings 1 and 2 on the
    /// nodes given: the chosen ring's centre and radius.
    fn nearest_edge(ring1: Vec3, ring2: Vec3, from: Vec3) -> (Vec3, f32) {
        let mut world = World::default();
        let t = creature(&mut world, Vec3::new(500.0, 500.0, 0.0));
        world.get_mut(t).unwrap().appearance = 7;
        world.get_mut(t).unwrap().creature.crust_nodes = vec![(40, ring1), (41, ring2)];
        let tables = EdgeTables;
        let mut f = Functions::new(&mut world);
        f.data = Some(&tables);
        nearest_usable_ring(&f, t, from).unwrap()
    }

    /// 0x007CBCCB, 0x007CBCF2: one key per ring, key i ring i's: the ring chosen answers its own centre and its own radius,
    /// whichever index it is, ring 0 included.
    #[test]
    fn edge_keys_are_one_per_ring_each_its_own() {
        let (a, b) = (Vec3::new(-10.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0));
        let ring1 = ring_radius(3.0);
        let ring2 = ring_radius(0.5);
        assert_eq!(nearest_edge(a, b, Vec3::new(-9.0, 0.0, 0.0)), (a, ring1));
        assert_eq!(nearest_edge(a, b, Vec3::new(9.0, 0.0, 0.0)), (b, ring2));
        // Ring 0 is a key too: from beside the creature itself its ring wins.
        assert_eq!(
            nearest_edge(a, b, Vec3::new(500.0, 500.0, 0.0)),
            (Vec3::new(500.0, 500.0, 0.0), ring_radius(0.5))
        );
    }

    /// 0x007CBD13..0x007CBD54: the distance is to the stored centre in three dimensions, z counting. Ring 1 (4.3) at 8 m
    /// straight up is 3.7 from its edge; ring 2 (1.8) 5 m along x is 3.2, and is taken, though in plan ring 1 holds the point.
    #[test]
    fn edge_keys_count_the_height() {
        let up = Vec3::new(0.0, 0.0, 8.0);
        let side = Vec3::new(5.0, 0.0, 0.0);
        assert_eq!(nearest_edge(up, side, Vec3::ZERO).0, side);
    }

    /// 0x007CBDB1: the radius is taken off unclamped, so a point inside a ring has a key below 0 and one deeper inside a
    /// smaller ring wins: on ring 2's centre its key is -1.8, below ring 1's 3 - 4.3 = -1.3, though ring 1 is the lower.
    #[test]
    fn edge_keys_go_below_zero_inside_a_ring() {
        let (ring1, ring2) = (Vec3::new(3.0, 0.0, 0.0), Vec3::ZERO);
        assert_eq!(nearest_edge(ring1, ring2, Vec3::ZERO).0, ring2);
        // On ring 2's circle its key is 0, below ring 1's 4.8 - 4.3 = 0.5.
        assert_eq!(
            nearest_edge(ring1, ring2, Vec3::new(-ring_radius(0.5), 0.0, 0.0)).0,
            ring2
        );
    }

    /// 0x007CBD5E then 0x007CBDB1: the key is the distance less the radius, not the squared distance less the squared radius:
    /// ring 1 (4.3) 6 m off is 1.7 from its edge and is taken over ring 2 (1.8) 3.6 m off at 1.8, which squared (9.72 against
    /// 17.51) would win.
    #[test]
    fn edge_keys_are_distance_less_radius_not_squared() {
        let (ring1, ring2) = (Vec3::new(-6.0, 0.0, 0.0), Vec3::new(3.6, 0.0, 0.0));
        assert_eq!(nearest_edge(ring1, ring2, Vec3::ZERO).0, ring1);
    }

    /// The distance (0x007CBD32..0x007CBD63): the difference in floats (`SUBPS`), the squares summed unrounded on the x87
    /// stack, the sum stored as a float, its square root stored as a float; `Vec3::distance` is that, and the key is it less
    /// the radius in floats.
    #[test]
    fn edge_key_distance_rounds_the_sum_then_the_root() {
        let centre = Vec3::new(1.1, -2.3, 0.7);
        for from in [
            Vec3::new(3.3, 4.4, 5.5),
            Vec3::new(-0.1, 1e-3, 7.25),
            Vec3::new(1e4, -3e3, 0.333),
        ] {
            let d = from - centre;
            let (x, y, z) = (f64::from(d.x), f64::from(d.y), f64::from(d.z));
            let sum = (x * x + y * y + z * z) as f32;
            let exe = f64::from(sum).sqrt() as f32;
            assert_eq!(from.distance(centre).to_bits(), exe.to_bits(), "{from:?}");
        }
    }

    /// `GetBodiesInArc` (0x007CC530, then `CeilToPlace` 0x007CAE80) takes ceil(ArcLength / 9) places from the start's: an arc
    /// from 350 to 10 goes round through place 0 (38, 39, 0), one from -10 to 10 too, and 80 to 100 holds place 10.
    #[test]
    fn an_arc_with_its_end_below_its_start_covers_the_places_across_0() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        world.get_mut(target).unwrap().orientation = Vec3::Y;
        let attacker = creature(&mut world, Vec3::new(0.0, -5.0, 0.0));
        spot(&mut world, attacker, target, &|_| true).unwrap();
        let north = creature(&mut world, Vec3::new(0.0, 1.9, 0.0));
        let east = creature(&mut world, Vec3::new(1.9, 0.0, 0.0));
        world
            .get_mut(target)
            .unwrap()
            .creature
            .perception
            .replace([north, east]);
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        assert_eq!(ring_facing(world.get(target).unwrap()), 0.0);
        assert_eq!(creatures_in_ring(&world, target, 350.0, 10.0, false, 0), [north]);
        assert_eq!(creatures_in_ring(&world, target, -10.0, 10.0, false, 0), [north]);
        assert_eq!(creatures_in_ring(&world, target, 80.0, 100.0, false, 0), [east]);
        assert!(creatures_in_ring(&world, target, 10.0, 10.0, false, 0).is_empty());
    }

    /// `MeleeRing::FloorToPlace` 0x007CAE30: an angle within the turn is in place floor(degrees / 9).
    #[test]
    fn floor_to_place_is_the_nine_degree_place_an_angle_is_in() {
        assert_eq!(floor_to_place(0.0), 0);
        assert_eq!(floor_to_place(8.99), 0);
        assert_eq!(floor_to_place(94.5), 10);
        assert_eq!(floor_to_place(359.99), 39);
    }

    /// 360, which `WrapAngle` leaves closed, is place 40, one past the last: the caller wraps it (`WrapPlaceIndex` 0x007CAFF0).
    #[test]
    fn floor_to_place_of_a_full_turn_is_one_past_the_last_place() {
        assert_eq!(floor_to_place(FULL_TURN), PLACES as u32);
        assert_eq!(floor_to_place(wrap_angle(720.0)), PLACES as u32);
    }

    /// 0x007CAE3D then the floor: an angle on a place's boundary, a whole number of places, begins that place.
    #[test]
    fn floor_to_place_puts_a_boundary_in_the_place_it_begins() {
        assert_eq!(floor_to_place(STEP), 1);
        assert_eq!(floor_to_place(90.0), 10);
        assert_eq!(floor_to_place(351.0), 39);
    }

    /// 0x007CAE6B: NaN stores the integer indefinite, 0x8000000000000000, whose low dword is 0.
    #[test]
    fn floor_to_place_of_nan_is_place_0() {
        assert_eq!(floor_to_place(f32::NAN), 0);
        assert_eq!(floor_to_place(wrap_angle(f32::NAN)), 0);
    }

    /// `MeleeRing::PointAtRingHeight` 0x007CAF30, called by `Claim` 0x007CC2B0: the attacker's x and y are kept and its z
    /// becomes the ring's, so one far above the target claims the same place, at the same point, as one level with it.
    #[test]
    fn point_at_ring_height_an_attacker_above_the_ring_claims_the_place_under_it_as_if_level() {
        let claimed = |z: f32| {
            let mut world = World::default();
            let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
            let attacker = creature(&mut world, Vec3::new(5.0, 1.0, z));
            spot(&mut world, attacker, target, &|_| true).unwrap()
        };
        let level = claimed(0.0);
        assert!(level.x > 1.8, "{level:?}");
        assert_eq!(claimed(40.0), level);
        assert_eq!(claimed(-40.0), level);
    }

    /// `PointAtRingHeight` 0x007CAF30, called by `MarkPerceivedBody` 0x007CC870: a perceived body's place is that of its x and
    /// y at the ring's height, so one high above the east of the ring stands on the east places.
    #[test]
    fn point_at_ring_height_a_body_above_the_ring_stands_on_the_place_under_it() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        world.get_mut(target).unwrap().orientation = Vec3::Y;
        let attacker = creature(&mut world, Vec3::new(0.0, -5.0, 0.0));
        spot(&mut world, attacker, target, &|_| true).unwrap();
        let east = creature(&mut world, Vec3::new(1.9, 0.0, 30.0));
        world.get_mut(target).unwrap().creature.perception.replace([east]);
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        assert_eq!(creatures_in_ring(&world, target, 80.0, 100.0, false, 0), [east]);
        assert!(creatures_in_ring(&world, target, 260.0, 280.0, false, 0).is_empty());
    }

    /// The point `r` from `centre` at `degrees` clockwise from +Y.
    fn toward(centre: Vec2, degrees: f32, r: f32) -> Vec2 {
        let a = degrees.to_radians();
        centre + Vec2::new(a.sin(), a.cos()) * r
    }

    /// `MeleeRing::PlaceOfPoint` 0x007CAF60: the places run clockwise from +Y, 0 north, 10 east, 20 south, 30 west.
    #[test]
    fn place_of_point_runs_clockwise_from_north() {
        let o = Vec2::ZERO;
        assert_eq!(place_of_point(o, Vec2::new(0.0, 2.0)), 0);
        assert_eq!(place_of_point(o, toward(o, 4.5, 2.0)), 0);
        assert_eq!(place_of_point(o, toward(o, 94.5, 2.0)), 10);
        assert_eq!(place_of_point(o, toward(o, 184.5, 2.0)), 20);
        assert_eq!(place_of_point(o, toward(o, 274.5, 2.0)), 30);
    }

    /// `WrapAngle` (0x007CAFD5): a point just west of north, a negative signed angle, is in the last places.
    #[test]
    fn place_of_point_just_west_of_north_is_the_last_place() {
        let o = Vec2::ZERO;
        assert_eq!(place_of_point(o, toward(o, 355.5, 2.0)), PLACES as u32 - 1);
        assert_eq!(place_of_point(o, toward(o, -4.5, 2.0)), PLACES as u32 - 1);
        assert_eq!(place_of_point(o, toward(o, 342.0 + 4.5, 2.0)), PLACES as u32 - 2);
    }

    /// `FloorToPlace` (0x007CAFE4): a bearing within a place's nine degrees is floored to it.
    #[test]
    fn place_of_point_floors_the_bearing_to_its_place() {
        let o = Vec2::ZERO;
        assert_eq!(place_of_point(o, toward(o, 89.5, 2.0)), 9);
        assert_eq!(place_of_point(o, toward(o, 90.5, 2.0)), 10);
        assert_eq!(place_of_point(o, toward(o, 98.5, 2.0)), 10);
        assert_eq!(place_of_point(o, toward(o, 99.5, 2.0)), 11);
    }

    /// `Vector3::Normalized` (0x007CAF87) before the angle: only the direction counts.
    #[test]
    fn place_of_point_depends_on_direction_not_distance() {
        let o = Vec2::ZERO;
        for degrees in [13.0, 130.0, 260.0] {
            let near = place_of_point(o, toward(o, degrees, 0.5));
            assert_eq!(place_of_point(o, toward(o, degrees, 50.0)), near, "{degrees}");
        }
    }

    /// `Vector3::Normalized` 0x00451A30: a squared length below 1e-6 is (1, 0, 0), a bearing of 90, place 10.
    #[test]
    fn place_of_point_within_a_millimetre_of_the_centre_is_place_10() {
        let o = Vec2::new(3.0, -2.0);
        assert_eq!(place_of_point(o, o), 10);
        assert_eq!(place_of_point(o, o + Vec2::new(0.0, 0.0005)), 10);
        assert_eq!(place_of_point(o, o + Vec2::new(-0.0005, -0.0005)), 10);
        assert_eq!(place_of_point(o, o + Vec2::new(0.0, 0.01)), 0);
    }

    /// 0x007CAF7E: the difference is from the ring's centre, so the same offset from any centre is the same place.
    #[test]
    fn place_of_point_is_taken_from_the_rings_centre() {
        let here = Vec2::new(100.0, -40.0);
        assert_eq!(place_of_point(here, toward(here, 184.5, 2.0)), 20);
        assert_eq!(
            place_of_point(here, Vec2::new(0.0, 2.0)),
            place_of_point(Vec2::ZERO, Vec2::new(-100.0, 42.0))
        );
    }

    /// `WrapAngle` (0x007CAFD5) is closed at 360, but no bearing reaches it: the place is one of the ring's 40. A point due
    /// north but for a hair of west is the angle -0, place 0; one a little further west is under 360, the last place.
    #[test]
    fn place_of_point_is_always_one_of_the_rings_places() {
        let o = Vec2::ZERO;
        assert_eq!(place_of_point(o, Vec2::new(-0.000001, 2.0)), 0);
        assert_eq!(place_of_point(o, Vec2::new(-0.01, 2.0)), PLACES as u32 - 1);
        for tenth in -3600..=3600 {
            let degrees = tenth as f32 * 0.1;
            assert!(place_of_point(o, toward(o, degrees, 3.0)) < PLACES as u32, "{degrees}");
        }
    }

    /// `Claim` (0x007CC2B0) starts at `PlaceOfPoint` of the attacker: one alone on an open ring stands in the place under it.
    #[test]
    fn place_of_point_is_where_a_claim_starts() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let from = toward(Vec2::ZERO, 200.0, 5.0);
        let attacker = creature(&mut world, Vec3::new(from.x, from.y, 0.0));
        let got = spot(&mut world, attacker, target, &|_| true).unwrap();
        assert_eq!(place_of_point(Vec2::ZERO, got), place_of_point(Vec2::ZERO, from));
    }

    /// `MeleeRing::WrapPlaceIndex` 0x007CAFF0: an index on the ring is kept.
    #[test]
    fn wrap_place_index_keeps_an_index_on_the_ring() {
        assert_eq!(wrap_place_index(0), 0);
        assert_eq!(wrap_place_index(17), 17);
        assert_eq!(wrap_place_index(PLACES as i32 - 1), PLACES as i32 - 1);
    }

    /// 0x007CAFFB: a negative index has the count added once.
    #[test]
    fn wrap_place_index_adds_the_count_to_a_negative_index() {
        assert_eq!(wrap_place_index(-1), 39);
        assert_eq!(wrap_place_index(-21), 19);
        assert_eq!(wrap_place_index(-(PLACES as i32)), 0);
    }

    /// 0x007CAFFB: only once, so an index more than a turn below 0 stays below 0, no place.
    #[test]
    fn wrap_place_index_leaves_an_index_more_than_a_turn_below_0_out_of_range() {
        assert_eq!(wrap_place_index(-41), -1);
        assert_eq!(wrap_place_index(-80), -40);
        assert_eq!(wrap_place_index(-100), -60);
    }

    /// `IDIV` 0x007CB008: an index past the last place is taken modulo the count, however far past.
    #[test]
    fn wrap_place_index_takes_an_index_past_the_last_modulo_the_count() {
        assert_eq!(wrap_place_index(PLACES as i32), 0);
        assert_eq!(wrap_place_index(79), 39);
        assert_eq!(wrap_place_index(85), 5);
        assert_eq!(wrap_place_index(400), 0);
        assert_eq!(wrap_place_index(i32::MAX), i32::MAX % 40);
    }

    const NOBODY: [u32; 4] = [OBJECT_INVALID; 4];

    /// `MeleeRing::PlaceFree` 0x007CAED4: a disabled place is never free, near or not, held or not.
    #[test]
    fn place_free_a_disabled_place_is_never_free() {
        assert!(!place_free(true, false, NOBODY, 7, false));
        assert!(!place_free(true, false, NOBODY, 7, true));
        assert!(!place_free(true, false, [7; 4], 7, true));
    }

    /// 0x007CAEDF..0x007CAEEA: a near-only place is refused to an attacker outside the stand radius.
    #[test]
    fn place_free_a_near_only_place_is_not_free_from_outside_the_stand_radius() {
        assert!(!place_free(false, true, NOBODY, 7, false));
    }

    /// 0x007CAEE5: a near-only place is free to an attacker inside the stand radius.
    #[test]
    fn place_free_a_near_only_place_is_free_from_inside_the_stand_radius() {
        assert!(place_free(false, true, NOBODY, 7, true));
    }

    /// 0x007CAEEC..0x007CAEFA: another's perceived body on the place holds it.
    #[test]
    fn place_free_another_body_holds_the_place() {
        assert!(!place_free(
            false,
            false,
            [8, OBJECT_INVALID, OBJECT_INVALID, OBJECT_INVALID],
            7,
            true
        ));
    }

    /// 0x007CAEFC..0x007CAF06: another's guard mark holds the place.
    #[test]
    fn place_free_another_guard_holds_the_place() {
        assert!(!place_free(
            false,
            false,
            [OBJECT_INVALID, 8, OBJECT_INVALID, OBJECT_INVALID],
            7,
            true
        ));
    }

    /// 0x007CAF08..0x007CAF12: another's margin holds the place.
    #[test]
    fn place_free_another_margin_holds_the_place() {
        assert!(!place_free(
            false,
            false,
            [OBJECT_INVALID, OBJECT_INVALID, 8, OBJECT_INVALID],
            7,
            true
        ));
    }

    /// 0x007CAF14..0x007CAF1E: another's claim holds the place.
    #[test]
    fn place_free_another_claim_holds_the_place() {
        assert!(!place_free(
            false,
            false,
            [OBJECT_INVALID, OBJECT_INVALID, OBJECT_INVALID, 8],
            7,
            true
        ));
    }

    /// 0x007CAEF8, 0x007CAF04, 0x007CAF10, 0x007CAF1C: each holder may be the attacker itself.
    #[test]
    fn place_free_the_attackers_own_holds_leave_the_place_free_to_it() {
        assert!(place_free(false, false, [7; 4], 7, false));
        assert!(place_free(
            false,
            false,
            [7, OBJECT_INVALID, 7, OBJECT_INVALID],
            7,
            false
        ));
        assert!(!place_free(false, false, [7; 4], 8, false));
    }

    /// 0x007CAF20: an open place nobody holds is free.
    #[test]
    fn place_free_an_open_unheld_place_is_free() {
        assert!(place_free(false, false, NOBODY, 7, false));
    }

    /// Fixture: the run tests' target row, its disabled arc closing one place.
    const RUN_TARGET_ROW: i32 = 10;
    /// Fixture: an attacker row so narrow its run is its centre place alone.
    const RUN_TINY_ROW: i32 = 11;
    const RUN_TINY_SPACE: f32 = 0.05;

    /// apr_base rows for the run tests: [`RUN_TARGET_ROW`]'s disabled arc is the 9 degrees of place `closed` from its facing
    /// (none where `None`), [`WIDE_ROW`] and [`RUN_TINY_ROW`] are wider and narrower attackers, every other row is [`PLAIN_SPACE`].
    fn closed_place(closed: Option<i32>) -> crate::test_support::TableRows {
        let rows = crate::test_support::TableRows::default()
            .float(TABLE_APPEARANCE, "PerSpace", WIDE_ROW, WIDE_SPACE)
            .float(TABLE_APPEARANCE, "PerSpace", RUN_TINY_ROW, RUN_TINY_SPACE)
            .float(TABLE_APPEARANCE, "PerSpace", crate::test_support::ANY, PLAIN_SPACE);
        match closed {
            Some(p) => rows
                .float(
                    TABLE_APPEARANCE,
                    "MeleeRingDisabledStart",
                    RUN_TARGET_ROW,
                    p as f32 * STEP,
                )
                .float(
                    TABLE_APPEARANCE,
                    "MeleeRingDisabledEnd",
                    RUN_TARGET_ROW,
                    (p + 1) as f32 * STEP,
                ),
            None => rows,
        }
    }

    /// A target of [`RUN_TARGET_ROW`] at the origin facing +Y (its arc's bearings are the places' own).
    fn run_target(world: &mut World) -> u32 {
        let t = of_row(world, RUN_TARGET_ROW, Vec3::ZERO);
        world.get_mut(t).unwrap().orientation = Vec3::Y;
        t
    }

    /// The place `attacker` is given on `target`'s ring with place `closed` disabled, every point fitting; `claim` claims it.
    fn run_place(world: &mut World, attacker: u32, target: u32, closed: Option<i32>, claim: bool) -> u32 {
        let tables = closed_place(closed);
        let mut f = Functions::new(world);
        f.data = Some(&tables);
        let got = melee_ring_spot(&mut f, attacker, target, claim, &|_, _| Some(0.0)).unwrap();
        place_of_point(Vec2::ZERO, got)
    }

    /// The place an attacker of `row` at `degrees` from the target is given, with place `closed` disabled, on a fresh ring.
    fn run_place_from(row: i32, degrees: f32, closed: Option<i32>) -> u32 {
        let mut world = World::default();
        let target = run_target(&mut world);
        let from = toward(Vec2::ZERO, degrees, 5.0);
        let a = of_row(&mut world, row, from.extend(0.0));
        run_place(&mut world, a, target, closed, false)
    }

    /// The h of an attacker of `space` on a [`PLAIN_SPACE`] target's ring: `Claim` (0x007CC2B0) passes `WidthInPlaces` less 1
    /// (0x007CC3A2) as RunFree's count, halved (0x007CB019).
    fn run_h(space: f32) -> i32 {
        let radius = ring_radius(PLAIN_SPACE);
        run_half(Vec3::ZERO, radius, space, stand_radius(radius, space, 0.0))
    }

    /// `MeleeRing::Claim` 0x007CC2FB..0x007CC313: the stand radius is (radius - 0.1) + space + offset summed on the x87 stack and
    /// stored as a float once. At 2^24 a float's step is 1 below and 2 above: summed wide, 2^24 - 0.1 + 0.6 + 0.6 is 2^24 + 1.1,
    /// which rounds to 2^24 + 2; rounded at each sum as floats it would stay 2^24.
    #[test]
    fn claim_0x007cc2b0_stand_radius_is_summed_wide_and_rounded_once() {
        let big = 16_777_216.0_f32;
        assert_eq!(stand_radius(big, 0.6, 0.6), big + 2.0);
        assert_eq!(((big - RADIUS_PAD) + 0.6) + 0.6, big, "the float sums lose it");
        // An everyday ring: radius 1.65 + 0.35 - 0.1 + offset.
        let r = ring_radius(PLAIN_SPACE);
        let want = ((f64::from(r) - f64::from(RADIUS_PAD)) + f64::from(PLAIN_SPACE) + 0.25_f64) as f32;
        assert_eq!(stand_radius(r, PLAIN_SPACE, 0.25), want);
    }

    /// apr_base rows whose [`RUN_TARGET_ROW`] has the disabled arc from the first to the second, every row [`PLAIN_SPACE`].
    fn arc_table(start: f32, end: f32) -> crate::test_support::TableRows {
        crate::test_support::TableRows::default()
            .float(TABLE_APPEARANCE, "PerSpace", crate::test_support::ANY, PLAIN_SPACE)
            .float(TABLE_APPEARANCE, "MeleeRingDisabledStart", RUN_TARGET_ROW, start)
            .float(TABLE_APPEARANCE, "MeleeRingDisabledEnd", RUN_TARGET_ROW, end)
    }

    /// 0x007CC2DA..0x007CC2E5 `TEST AH, 0x1`: a ring whose arc is a full turn or more answers false at once and is not marked; an
    /// arc not a number compares unordered, which sets C0 as "below 360" does, so the claim goes on and takes a place.
    #[test]
    fn claim_0x007cc2b0_a_full_turn_arc_answers_false_and_one_not_a_number_claims() {
        let try_claim = |start: f32, end: f32| {
            let mut world = World::default();
            let target = run_target(&mut world);
            let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
            let tables = arc_table(start, end);
            let mut f = Functions::new(&mut world);
            f.data = Some(&tables);
            let got = melee_ring_spot(&mut f, a, target, true, &|_, _| Some(0.0));
            (got.is_some(), held_by(&world, target, a, |r| r.claim).len())
        };
        assert_eq!(try_claim(0.0, 0.0), (true, 3));
        assert_eq!(try_claim(0.0, 180.0), (true, 3));
        assert_eq!(try_claim(0.0, FULL_TURN), (false, 0));
        assert_eq!(try_claim(f32::NAN, 0.0), (true, 3));
        assert_eq!(try_claim(0.0, f32::NAN), (true, 3));
    }

    /// 0x007CC317..0x007CC32B: the run is `WidthInPlaces` (0x007CB9E0) of the ring's radius over the stored stand radius,
    /// times the attacker's personal space, the product stored as a float: a wide attacker's claim holds that many places.
    #[test]
    fn claim_0x007cc2b0_the_run_is_width_in_places_of_radius_over_stand_radius_times_space() {
        let radius = ring_radius(PLAIN_SPACE);
        let den = stand_radius(radius, WIDE_SPACE, 0.0);
        let width = (f64::from(radius) / f64::from(den) * f64::from(WIDE_SPACE)) as f32;
        let places = width_in_places(Vec3::ZERO, radius, width) as usize;
        assert!(places >= 5, "{places}");
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::ZERO);
        let a = of_row(&mut world, WIDE_ROW, Vec3::new(0.0, -5.0, 0.0));
        ask(&mut world, a, target, true).unwrap();
        assert_eq!(held_by(&world, target, a, |r| r.claim).len(), places);
    }

    /// `MeleeRingSpot` over [`SPOT_TABLES`] where a point fits only within 1.5 of the origin, inside the plain stand radius:
    /// only `StandPoint`'s inward retry (0x007CBA90), which the near flag allows, finds one.
    fn ask_inside(world: &mut World, attacker: u32, target: u32) -> Option<Vec2> {
        let mut f = Functions::new(world);
        f.data = Some(&SPOT_TABLES);
        melee_ring_spot(&mut f, attacker, target, true, &|p, _| {
            (p.length() <= 1.5).then_some(0.0)
        })
    }

    /// 0x007CC2F6, 0x007CC346..0x007CC388: the distance is the attacker's point at the ring's height less the centre, so an
    /// attacker 1 from the centre in plan and far above or below it is inside the stand radius, as one level with it is.
    #[test]
    fn claim_0x007cc2b0_the_distance_is_in_plan_at_the_rings_height() {
        assert!(stand_radius(ring_radius(PLAIN_SPACE), PLAIN_SPACE, 0.0) > 1.5);
        let inside = |z: f32| {
            let mut world = World::default();
            let target = of_row(&mut world, PLAIN_ROW, Vec3::ZERO);
            let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 1.0, z));
            ask_inside(&mut world, a, target)
        };
        let level = inside(0.0).unwrap();
        assert!(level.length() <= 1.5 && level.length() > 1.0, "{level:?}");
        assert_eq!(inside(40.0), Some(level));
        assert_eq!(inside(-40.0), Some(level));
    }

    /// 0x007CC38C..0x007CC39D: the near flag is the distance below the stand radius. An attacker beyond it is refused the
    /// inward retry, so with no point fitting at the stand radius it is given no place; one inside it is.
    #[test]
    fn claim_0x007cc2b0_only_an_attacker_inside_the_stand_radius_is_near() {
        let from = |y: f32| {
            let mut world = World::default();
            let target = of_row(&mut world, PLAIN_ROW, Vec3::ZERO);
            let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, y, 0.0));
            ask_inside(&mut world, a, target)
        };
        assert!(from(1.0).is_some());
        assert!(from(5.0).is_none());
        assert!(from(2.0).is_none());
    }

    /// 0x007CC3EF..0x007CC40D: a place passes only with its whole run free to the attacker (`PlaceFree` 0x007CAED0, `RunFree`
    /// 0x007CB010). Its own claim and margin do not block it, so asking again finds the same point; another attacker under
    /// the same place is kept off the run 39, 0, 1 and its margin 37, 38, 2, 3, and gets place 35, the first with a free run.
    #[test]
    fn claim_0x007cc2b0_own_holds_do_not_block_a_place_and_anothers_do() {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::ZERO);
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
        let b = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
        let first = ask(&mut world, a, target, true).unwrap();
        assert_eq!(place_of_point(Vec2::ZERO, first), 0);
        assert_eq!(ask(&mut world, a, target, false), Some(first));
        let other = ask(&mut world, b, target, false).unwrap();
        assert_eq!(place_of_point(Vec2::ZERO, other), 35);
    }

    /// 0x007CC46B..0x007CC46F: with the claim flag clear the place is answered and the ring is not marked: no claim, no
    /// margin, no claimant.
    #[test]
    fn claim_0x007cc2b0_a_find_answers_the_place_and_marks_nothing() {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::ZERO);
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
        let found = ask(&mut world, a, target, false).unwrap();
        assert_eq!(place_of_point(Vec2::ZERO, found), 0);
        assert!(held_by(&world, target, a, |r| r.claim).is_empty());
        assert!(held_by(&world, target, a, |r| r.margin).is_empty());
        assert!(world.melee.holders(target, 0).is_empty());
        assert_eq!(ask(&mut world, a, target, true), Some(found));
    }

    /// 0x007CC3B3..0x007CC3C8, the sign flipped at 0x007CC446: after the place under the attacker come c - 1, c + 1, c - 2, ...
    /// so with the attacker's own place closed the one below it is taken, not the one above (place 0's below is 39, wrapped).
    #[test]
    fn claim_0x007cc2b0_tries_the_place_below_before_the_place_above() {
        assert_eq!(run_place_from(RUN_TINY_ROW, 4.5, Some(0)), PLACES as u32 - 1);
        assert_eq!(run_place_from(RUN_TINY_ROW, 13.5, Some(1)), 0);
        assert_eq!(run_place_from(RUN_TINY_ROW, 184.5, Some(20)), 19);
    }

    /// 0x007CC439..0x007CC440: a place whose run is free but where `StandPoint` (0x007CBA90) fits no point is passed over and
    /// the search goes on: with no point fitting over place 0, the attacker under it is given place 39, and claims it.
    #[test]
    fn claim_0x007cc2b0_a_place_with_no_fitting_point_is_passed_over() {
        let mut world = World::default();
        let target = run_target(&mut world);
        let a = of_row(&mut world, RUN_TINY_ROW, toward(Vec2::ZERO, 4.5, 5.0).extend(0.0));
        let tables = closed_place(None);
        let mut f = Functions::new(&mut world);
        f.data = Some(&tables);
        let fits = |p: Vec2, _: f32| (place_of_point(Vec2::ZERO, p) != 0).then_some(0.0);
        let got = melee_ring_spot(&mut f, a, target, true, &fits).unwrap();
        assert_eq!(place_of_point(Vec2::ZERO, got), PLACES as u32 - 1);
        assert_eq!(held_by(&world, target, a, |r| r.claim), [PLACES - 1]);
    }

    /// 0x007CC483..0x007CC4D2: a claim writes the attacker over its run c - h..c + h (here 39, 0, 1 about place 0), its margin
    /// from c - h - 1 down and c + h + 1 up (`MarkClaimMargin` 0x007CB870: 37, 38, 2, 3), and puts it on the claimant list.
    #[test]
    fn claim_0x007cc2b0_marks_the_run_the_margin_and_the_claimant() {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::ZERO);
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
        ask(&mut world, a, target, true).unwrap();
        assert_eq!(held_by(&world, target, a, |r| r.claim), [0, 1, 39]);
        assert_eq!(held_by(&world, target, a, |r| r.margin), [2, 3, 37, 38]);
        let claimants: Vec<u32> = world.melee.holders(target, 0).iter().map(|(h, _)| *h).collect();
        assert_eq!(claimants, [a]);
    }

    /// 0x007CC453..0x007CC459: with no place passing in the whole ring (here no point fits anywhere) the answer is false and
    /// the ring is left as it was: no claim, no margin, no claimant.
    #[test]
    fn claim_0x007cc2b0_no_place_passing_answers_false_and_marks_nothing() {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::ZERO);
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
        let mut f = Functions::new(&mut world);
        f.data = Some(&SPOT_TABLES);
        assert!(melee_ring_spot(&mut f, a, target, true, &|_, _| None).is_none());
        assert!(held_by(&world, target, a, |r| r.claim).is_empty());
        assert!(held_by(&world, target, a, |r| r.margin).is_empty());
        assert!(world.melee.holders(target, 0).is_empty());
    }

    /// `MeleeRing::RunFree` 0x007CB010: the count Claim passes is the run's width less one, 2h, and RunFree halves it
    /// (0x007CB019): a wide attacker's run reaches h places each side, so a closed place h away keeps it off place 0 and one
    /// h + 1 away does not.
    #[test]
    fn run_free_checks_half_the_count_each_side_of_the_centre() {
        let h = run_h(WIDE_SPACE);
        assert!(h >= 2, "{h}");
        assert_ne!(run_place_from(WIDE_ROW, 4.5, Some(h)), 0);
        assert_ne!(run_place_from(WIDE_ROW, 4.5, Some(PLACES as i32 - h)), 0);
        assert_eq!(run_place_from(WIDE_ROW, 4.5, Some(h + 1)), 0);
        assert_eq!(run_place_from(WIDE_ROW, 4.5, Some(PLACES as i32 - h - 1)), 0);
    }

    /// 0x007CB020..0x007CB028: with h = 0 RunFree is true without looking at a place, so an attacker whose run is one place
    /// wide takes place 0 with its neighbours either side closed.
    #[test]
    fn run_free_of_a_one_place_run_checks_no_neighbour() {
        assert_eq!(run_h(RUN_TINY_SPACE), 0);
        assert_eq!(run_place_from(RUN_TINY_ROW, 4.5, None), 0);
        assert_eq!(run_place_from(RUN_TINY_ROW, 4.5, Some(1)), 0);
        assert_eq!(run_place_from(RUN_TINY_ROW, 4.5, Some(PLACES as i32 - 1)), 0);
    }

    /// 0x007CB0B7..0x007CB0C0: every place of the run free, RunFree is true and the place under the attacker is taken.
    #[test]
    fn run_free_a_run_free_throughout_is_taken() {
        assert_eq!(run_place_from(PLAIN_ROW, 4.5, None), 0);
        assert_eq!(run_place_from(WIDE_ROW, 4.5, None), 0);
        assert_eq!(run_place_from(PLAIN_ROW, 184.5, None), 20);
    }

    /// 0x007CB087, 0x007CB0AD: one place not free, on either side at any k from 1 to h, makes RunFree false and the claim
    /// moves off place 0.
    #[test]
    fn run_free_any_one_place_of_the_run_not_free_fails_it() {
        let h = run_h(WIDE_SPACE);
        for k in 1..=h {
            assert_ne!(run_place_from(WIDE_ROW, 4.5, Some(k)), 0, "c + {k}");
            assert_ne!(run_place_from(WIDE_ROW, 4.5, Some(PLACES as i32 - k)), 0, "c - {k}");
        }
    }

    /// RunFree starts at k = 1 (0x007CB01B); the centre place is `Claim`'s own `PlaceFree` (0x007CC3EF) before it calls
    /// RunFree (0x007CC406): closed, it is not taken, even by a run one place wide.
    #[test]
    fn run_free_the_centre_place_is_claims_own_check() {
        assert_ne!(run_place_from(PLAIN_ROW, 4.5, Some(0)), 0);
        assert_ne!(run_place_from(RUN_TINY_ROW, 4.5, Some(0)), 0);
    }

    /// 0x007CB04A, 0x007CB058: the run's indices wrap by `WrapPlaceIndex`, so place 39's run reaches 0 and place 0's reaches 39.
    #[test]
    fn run_free_a_run_wraps_round_the_ring() {
        assert_eq!(run_h(PLAIN_SPACE), 1);
        let last = PLACES as u32 - 1;
        assert_eq!(run_place_from(PLAIN_ROW, 355.5, None), last);
        assert_ne!(run_place_from(PLAIN_ROW, 355.5, Some(0)), last);
        assert_ne!(run_place_from(PLAIN_ROW, 355.5, Some(PLACES as i32 - 2)), last);
        assert_eq!(run_place_from(PLAIN_ROW, 355.5, Some(1)), last);
        assert_ne!(run_place_from(PLAIN_ROW, 4.5, Some(PLACES as i32 - 1)), 0);
    }

    /// 0x007CB07B..0x007CB080, 0x007CB0A1..0x007CB0A6: each place of the run is `PlaceFree` with the claim's attacker. Another's
    /// margin on place 1 (its claim on place 4: run 3 to 5, margin 1, 2, 6, 7) keeps a run about place 0 off it; the same
    /// claim on place 5 (margin 2, 3) is beyond the run; the attacker's own claim and margin there leave it free to it.
    #[test]
    fn run_free_places_are_free_to_the_claims_attacker() {
        assert_eq!(run_h(PLAIN_SPACE), 1);
        for (other, want_zero) in [(4, false), (5, true)] {
            let mut world = World::default();
            let target = run_target(&mut world);
            let degrees = other as f32 * STEP + STEP / 2.0;
            let b = of_row(&mut world, PLAIN_ROW, toward(Vec2::ZERO, degrees, 5.0).extend(0.0));
            assert_eq!(run_place(&mut world, b, target, None, true), other);
            let a = of_row(&mut world, PLAIN_ROW, toward(Vec2::ZERO, 4.5, 5.0).extend(0.0));
            assert_eq!(
                run_place(&mut world, a, target, None, false) == 0,
                want_zero,
                "other on {other}"
            );
        }
        let mut world = World::default();
        let target = run_target(&mut world);
        let a = of_row(&mut world, PLAIN_ROW, toward(Vec2::ZERO, 4.5, 5.0).extend(0.0));
        assert_eq!(run_place(&mut world, a, target, None, true), 0);
        assert_eq!(run_place(&mut world, a, target, None, false), 0);
    }

    /// `MeleeRing::ClearDisabled` 0x007CB180 (0x007CB192), first in `MarkDisabledArc` 0x007CB240: the arc is marked afresh, so
    /// with place 0 closed under the target's facing +Y an attacker due north is kept off it, and once the target has turned a
    /// quarter the old place is open again and taken.
    #[test]
    fn clear_disabled_a_place_an_old_arc_closed_is_open_again() {
        let mut world = World::default();
        let target = run_target(&mut world);
        let a = of_row(&mut world, PLAIN_ROW, toward(Vec2::ZERO, 4.5, 5.0).extend(0.0));
        assert_ne!(run_place(&mut world, a, target, Some(0), false), 0);
        world.get_mut(target).unwrap().orientation = Vec3::X;
        assert_eq!(run_place(&mut world, a, target, Some(0), false), 0);
    }

    /// 0x007CB192: only the disabled byte is cleared. Another attacker's claim on place 4 (its margin on 1) made under one
    /// facing still holds after the target turns and its arc is marked again, so a run about place 0 stays off it.
    #[test]
    fn clear_disabled_leaves_the_holders() {
        let mut world = World::default();
        let target = run_target(&mut world);
        let b = of_row(
            &mut world,
            PLAIN_ROW,
            toward(Vec2::ZERO, 4.0 * STEP + STEP / 2.0, 5.0).extend(0.0),
        );
        assert_eq!(run_place(&mut world, b, target, Some(20), true), 4);
        world.get_mut(target).unwrap().orientation = Vec3::X;
        let a = of_row(&mut world, PLAIN_ROW, toward(Vec2::ZERO, 4.5, 5.0).extend(0.0));
        assert_ne!(run_place(&mut world, a, target, Some(20), false), 0);
        assert_eq!(
            world
                .melee
                .holders(target, 0)
                .iter()
                .map(|(h, _)| *h)
                .collect::<Vec<_>>(),
            [b]
        );
    }

    /// The place found for an attacker due north, 5 m off, on the ring of a [`PLAIN_ROW`] target at the origin standing at
    /// `target_z`, the host's half of `PointFits` (cell height where the circle is clear) being `fits`.
    fn fit_place(target_z: f32, fits: &dyn Fn(Vec2, f32) -> Option<f32>) -> Option<Vec3> {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 0.0, target_z));
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, target_z));
        let mut f = Functions::new(&mut world);
        f.data = Some(&SPOT_TABLES);
        melee_ring_place(&mut f, a, target, false, RingFit::By(fits))
    }

    /// The elevation of the direction from the origin to `p` at height `z`, as `PointFits` takes it: `Vector3::Elevation`
    /// (0x004EE5A0) of `Vector3::Normalized` (0x00451A30).
    fn elevation_at(p: Vec2, z: f32) -> f32 {
        Vec3::new(p.x, p.y, z).normalized().elevation()
    }

    /// The two adjacent float heights over `p` either side of [`SLOPE_DEGREES`]: the highest whose elevation is at most it and
    /// the next float up, whose elevation is over it. Stepped up a float at a time from the height of 59.99 degrees.
    fn heights_about_the_limit(p: Vec2) -> (f32, f32) {
        let mut z = p.length() * 59.99f32.to_radians().tan();
        assert!(elevation_at(p, z) <= SLOPE_DEGREES);
        loop {
            let next = f32::from_bits(z.to_bits() + 1);
            if elevation_at(p, next) > SLOPE_DEGREES {
                return (z, next);
            }
            z = next;
        }
    }

    /// 0x007CB103, 0x007CB108: the point is set to the cell's height under it, and that is the place's height.
    #[test]
    fn point_fits_the_point_takes_the_cell_height() {
        let got = fit_place(0.0, &|_, _| Some(0.5)).unwrap();
        assert_eq!(got.z, 0.5);
        assert_eq!(place_of_point(Vec2::ZERO, got.xy()), 0);
        assert!((got.xy().length() - stand(PLAIN_SPACE, 0.0)).abs() < 1e-4, "{got:?}");
    }

    /// 0x007CB13F against the double 60 at 0x00B03BF8, `TEST AH, 0x41; JP` at 0x007CB147: below 60 (C0) and equal (C3) both
    /// fall through, so the test is "at most 60". The steepest float height whose elevation is at most 60 fits; the next
    /// float up, over 60, fits nowhere.
    #[test]
    fn point_fits_a_slope_of_60_degrees_or_less_fits() {
        assert_eq!(f64::from(SLOPE_DEGREES), 60.0);
        let below = |p: Vec2, _: f32| Some(p.length() * 59.0f32.to_radians().tan());
        assert_eq!(place_of_point(Vec2::ZERO, fit_place(0.0, &below).unwrap().xy()), 0);
        let at_most = |p: Vec2, _: f32| Some(heights_about_the_limit(p).0);
        let got = fit_place(0.0, &at_most).unwrap();
        assert_eq!(place_of_point(Vec2::ZERO, got.xy()), 0);
        assert!(elevation_at(got.xy(), got.z) <= SLOPE_DEGREES);
        let over = |p: Vec2, _: f32| Some(heights_about_the_limit(p).1);
        assert_eq!(fit_place(0.0, &over), None);
    }

    /// 0x007CB132 (FABS), 0x007CB14A: more than 60 degrees above or below the ring's centre does not fit, so with every place
    /// that steep no place is given.
    #[test]
    fn point_fits_a_slope_over_60_degrees_up_or_down_does_not_fit() {
        for degrees in [61.0f32, -61.0] {
            let steep = move |p: Vec2, _: f32| Some(p.length() * degrees.to_radians().tan());
            assert_eq!(fit_place(0.0, &steep), None, "{degrees}");
        }
        let down = |p: Vec2, _: f32| Some(-p.length() * 59.0f32.to_radians().tan());
        assert!(fit_place(0.0, &down).is_some());
    }

    /// 0x007CB14A: an unordered compare (C0, C2, C3: even parity) jumps to the false answer, so a height not a number fits
    /// nowhere.
    #[test]
    fn point_fits_a_slope_not_a_number_does_not_fit() {
        assert_eq!(fit_place(0.0, &|_, _| Some(f32::NAN)), None);
    }

    /// 0x007CB10E, 0x007CB11A: the slope is from the ring's centre, its height included: ground at the target's height is
    /// level, and the same ground under a target 10 m up is too steep.
    #[test]
    fn point_fits_the_slope_is_from_the_rings_centre_in_three_dimensions() {
        let got = fit_place(10.0, &|_, _| Some(10.0)).unwrap();
        assert_eq!((place_of_point(Vec2::ZERO, got.xy()), got.z), (0, 10.0));
        assert_eq!(fit_place(10.0, &|_, _| Some(0.0)), None);
        assert_eq!(fit_place(0.0, &|_, _| Some(10.0)), None);
    }

    /// Fixture: a target row whose ring's radius is the least (`PerSpace` the reach negated: 0 before the clamp), and an
    /// attacker row of no personal space, so the stand point is within a micrometre of the ring's centre.
    const POINT_TARGET_ROW: i32 = 20;
    const POINT_ATTACKER_ROW: i32 = 21;

    const POINT_TABLES: crate::test_support::Tables = crate::test_support::Tables {
        floats: &[
            (TABLE_APPEARANCE, "PerSpace", POINT_TARGET_ROW, -MELEE_REACH),
            (TABLE_APPEARANCE, "PerSpace", POINT_ATTACKER_ROW, 0.0),
            (TABLE_APPEARANCE, "PerSpace", crate::test_support::ANY, PLAIN_SPACE),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// `Vector3::Normalized` (0x00451A30, CALL 0x007CB123) gives (1, 0, 0) for a difference within a millimetre, so a stand
    /// point on the ring's centre is level whatever the small height difference: half a millimetre up fits, where the same
    /// rise over a plain ring's stand distance is nothing and over a micrometre would be near vertical.
    #[test]
    fn point_fits_a_point_on_the_centre_is_level() {
        let mut world = World::default();
        let target = of_row(&mut world, POINT_TARGET_ROW, Vec3::ZERO);
        let a = of_row(&mut world, POINT_ATTACKER_ROW, Vec3::new(0.0, 5.0, 0.0));
        let mut f = Functions::new(&mut world);
        f.data = Some(&POINT_TABLES);
        let got = melee_ring_place(&mut f, a, target, false, RingFit::By(&|_, _| Some(0.0005))).unwrap();
        assert!(got.xy().length() < 1e-5, "{got:?}");
        assert_eq!(got.z, 0.0005);
    }

    /// CALL 0x007CB15E, 0x007CB165: a point whose slope passes but whose circle is not clear does not fit: the claim moves
    /// on from place 0, and with no circle clear anywhere no place is given.
    #[test]
    fn point_fits_needs_the_circle_clear() {
        let all_but_place_0 = |p: Vec2, _: f32| (place_of_point(Vec2::ZERO, p) != 0).then_some(0.0);
        let got = fit_place(0.0, &all_but_place_0).unwrap();
        assert_ne!(place_of_point(Vec2::ZERO, got.xy()), 0);
        assert_eq!(fit_place(0.0, &|_, _| None), None);
    }

    /// `CircleClear` (0x00A46FC0) as `PointFits` calls it: about the point with the radius it is given (0x007CB14C) and flags 1
    /// and 0 (0x007CB154, 0x007CB152), so a creature's stamp (kind 6) blocks, and one 1.5 m off blocks a wide circle only.
    #[test]
    fn point_fits_the_circle_is_the_radius_given_with_stamps_blocking() {
        use crate::ai::pathfinding::CreatureStamp;
        use crate::ai::pathfinding::grid::WalkGrid;
        let at = Vec2::new(10.0, 10.0);
        let stamped = |position: Vec2| {
            let mut grid = WalkGrid::test_grid(vec![OPEN_CELL; (LIFT_SIDE * LIFT_SIDE) as usize], LIFT_SIDE);
            let stamp = CreatureStamp {
                position,
                personal_space: PLAIN_SPACE,
                ghost: false,
                soft: false,
            };
            grid.place_creature(1, stamp);
            grid
        };
        let on = stamped(at);
        assert!(
            on.is_free_with(at, PLAIN_SPACE, false, false),
            "without flag 1 a stamp is open"
        );
        assert_eq!(ring_fits(Some(&on), at, PLAIN_SPACE), None);
        let off = stamped(at + Vec2::new(1.5, 0.0));
        assert_eq!(ring_fits(Some(&off), at, 0.1), Some(0.0));
        assert_eq!(ring_fits(Some(&off), at, 2.0), None);
    }

    /// 0x00A46FE0: `CircleClear` answers 0 for an area with no walk grid, so no point fits there.
    #[test]
    fn point_fits_nothing_fits_without_a_walk_grid() {
        assert_eq!(ring_fits(None, Vec2::new(1.0, 2.0), PLAIN_SPACE), None);
        assert_eq!(fit_place(0.0, &|p, _| ring_fits(None, p, PLAIN_SPACE)), None);
    }

    /// `MeleeRing::CeilToPlace` 0x007CAE80: an arc of whole places, divided by the ring's 9 degrees, is that many places.
    #[test]
    fn ceil_to_place_of_whole_places_is_that_many_places() {
        assert_eq!(ceil_to_place(0.0), 0);
        assert_eq!(ceil_to_place(STEP), 1);
        assert_eq!(ceil_to_place(90.0), 10);
        assert_eq!(ceil_to_place(FULL_TURN), PLACES as u32);
    }

    /// The ceiling (`ceil` 0x008E51D0): any part of a place counts as a whole one.
    #[test]
    fn ceil_to_place_counts_a_part_of_a_place_as_a_whole_one() {
        assert_eq!(ceil_to_place(0.01), 1);
        assert_eq!(ceil_to_place(9.5), 2);
        assert_eq!(ceil_to_place(20.0), 3);
        assert_eq!(ceil_to_place(359.99), 40);
    }

    /// The quotient is a float (0x007CAE8D) before the ceiling: the float just past 27 degrees reaches into a fourth place.
    #[test]
    fn ceil_to_place_of_an_arc_just_past_a_boundary_reaches_the_next_place() {
        assert_eq!(ceil_to_place(27.0), 3);
        assert_eq!(ceil_to_place(f32::from_bits(27.0f32.to_bits() + 1)), 4);
        assert_eq!(ceil_to_place(f32::from_bits(27.0f32.to_bits() - 1)), 3);
    }

    /// 0x007CAEBB/0x007CAEBF: a negative ceiling's low dword is its two's complement; one above -1 ceils to 0.
    #[test]
    fn ceil_to_place_of_a_negative_arc_is_its_low_dword() {
        assert_eq!(ceil_to_place(-9.5), 0xFFFF_FFFF);
        assert_eq!(ceil_to_place(-640.0), (-71i32) as u32);
        assert_eq!(ceil_to_place(-5.0), 0);
    }

    /// 0x007CAEBB: NaN stores the integer indefinite, 0x8000000000000000, whose low dword is 0.
    #[test]
    fn ceil_to_place_of_nan_is_0() {
        assert_eq!(ceil_to_place(f32::NAN), 0);
    }

    /// 0x007CAEBB: a quotient past 64 bits either way stores the integer indefinite, whose low dword is 0.
    #[test]
    fn ceil_to_place_past_64_bits_is_0() {
        assert_eq!(ceil_to_place(f32::MAX), 0);
        assert_eq!(ceil_to_place(-f32::MAX), 0);
        assert_eq!(ceil_to_place(f32::INFINITY), 0);
        assert_eq!(ceil_to_place(f32::NEG_INFINITY), 0);
    }

    /// 0x007CAEBF: a count within 64 bits but past 32 keeps only its low dword.
    #[test]
    fn ceil_to_place_past_32_bits_keeps_the_low_dword() {
        assert_eq!(ceil_to_place(9.0 * 4_294_967_296.0), 0);
        assert_eq!(ceil_to_place(81.0 * 536_870_912.0), 536_870_912);
    }

    /// `GetBodiesInArc` (0x007CC515) starts at the floored place of the arc's start: with a body due north covering the places
    /// up to one (found by arcs through the places' middles), an arc that ends on the next place's boundary starts below it, in
    /// the body's last place, and finds it; one that starts on the boundary starts in the next place and does not.
    #[test]
    fn an_arcs_places_start_at_the_floor_of_its_start() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        world.get_mut(target).unwrap().orientation = Vec3::Y;
        let attacker = creature(&mut world, Vec3::new(0.0, -5.0, 0.0));
        spot(&mut world, attacker, target, &|_| true).unwrap();
        let north = creature(&mut world, Vec3::new(0.0, 1.9, 0.0));
        world.get_mut(target).unwrap().creature.perception.replace([north]);
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        assert_eq!(ring_facing(world.get(target).unwrap()), 0.0);
        // The first place going clockwise from north that the body does not cover: an arc of one degree inside each place.
        let middle = |place: usize| place as f32 * STEP + 4.0;
        let holds =
            |place: usize| creatures_in_ring(&world, target, middle(place), middle(place) + 1.0, false, 0) == [north];
        assert!(holds(0));
        let free = (1..PLACES / 2)
            .find(|&place| !holds(place))
            .expect("the body covers less than half the ring");
        let boundary = free as f32 * STEP;
        assert_eq!(
            creatures_in_ring(&world, target, boundary - 0.1, boundary, false, 0),
            [north]
        );
        assert!(creatures_in_ring(&world, target, boundary, boundary + 0.1, false, 0).is_empty());
    }

    /// A ring disabled whole is skipped and the choice goes on: a dragon's attackers stand at its hands.
    #[test]
    fn a_dragon_is_attacked_at_its_hands() {
        let mut world = World::default();
        let dragon = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        world.get_mut(dragon).unwrap().appearance = 1;
        world.get_mut(dragon).unwrap().creature.crust_nodes =
            vec![(40, Vec3::new(3.0, 0.0, 0.0)), (41, Vec3::new(-3.0, 0.0, 0.0))];
        let a = creature(&mut world, Vec3::new(8.0, 0.0, 0.0));
        let tables = Tables;
        let mut f = Functions::new(&mut world);
        f.data = Some(&tables);
        let got = melee_ring_spot(&mut f, a, dragon, true, &|_, _| Some(0.0)).unwrap();
        // The nearer hand's ring (40, at +x): its stand radius 0.3 + 1.2 + 0.35.
        assert!((apart(got, Vec2::new(3.0, 0.0)) - 1.85).abs() < 1e-3, "{got:?}");
        assert!(world.melee.holders(dragon, 0).is_empty());
        assert_eq!(world.melee.holders(dragon, 1).len(), 1);
        // One with no meleering rows (apr_base row 3) has nowhere left to claim: -5, no fallback.
        let lone = creature(&mut world, Vec3::new(0.0, 30.0, 0.0));
        world.get_mut(lone).unwrap().appearance = 3;
        let b = creature(&mut world, Vec3::new(8.0, 30.0, 0.0));
        let mut f = Functions::new(&mut world);
        f.data = Some(&tables);
        assert_eq!(melee_ring_spot(&mut f, b, lone, true, &|_, _| Some(0.0)), None);
    }

    /// Fixture: the apr_base row whose ring 0 has an offset ([`CENTRE_OFFSET`]) and no meleering row.
    const OFFSET_ROW: i32 = 7;
    /// Fixture: the apr_base row whose ring 0 is disabled whole and whose ring 1 (`meleering1`) is on crust node [`HAND`].
    const HAND_ROW: i32 = 8;
    /// Fixture: ring 0's `MeleeRingOffset`, under [`MOST_OFFSET`].
    const CENTRE_OFFSET: f32 = 0.4;
    /// Ring 0's offset as `CreateMeleeRings` stores it (+0x24): [`CENTRE_OFFSET`] times [`OFFSET_SHARE`] (0x006AC39E).
    const STORED_OFFSET: f32 = CENTRE_OFFSET * OFFSET_SHARE;
    /// Fixture: ring 1's `CrustID`.
    const HAND: i32 = 40;

    /// apr_base rows [`OFFSET_ROW`] and [`HAND_ROW`], and `meleering1` (table 125) for [`HAND_ROW`], with an open arc.
    struct CentreTables;

    impl crate::world::game::Data for CentreTables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == TABLE_MELEERING + 1 && column == "CrustID" && row == HAND_ROW).then_some(HAND)
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (TABLE_APPEARANCE, "MeleeRingOffset", OFFSET_ROW) => Some(CENTRE_OFFSET),
                (TABLE_APPEARANCE, "MeleeRingDisabledEnd", HAND_ROW) => Some(FULL_TURN),
                (TABLE_APPEARANCE, "PerSpace", _) => Some(0.35),
                // Ring 1's own open arc: a column the row lacked would keep ring 0's whole circle (0x006AC445..0x006AC481).
                (t, "MeleeRingDisabledStart" | "MeleeRingDisabledEnd", HAND_ROW) if t == TABLE_MELEERING + 1 => {
                    Some(0.0)
                }
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == TABLE_MELEERING + 1).then_some(1)
        }
    }

    /// A creature of `appearance` at `at` with orientation vector `orientation` and crust nodes `nodes`, its ring centres made.
    fn centred(world: &mut World, appearance: i32, at: Vec3, orientation: Vec3, nodes: Vec<(i32, Vec3)>) -> u32 {
        let c = creature(world, at);
        let o = world.get_mut(c).unwrap();
        o.appearance = appearance;
        o.orientation = orientation;
        o.creature.crust_nodes = nodes;
        update_melee_ring_centre(world, c);
        c
    }

    /// The centre of the nearest usable ring of `target` from `from`.
    fn centre_of(world: &mut World, target: u32, from: Vec3) -> Vec3 {
        let mut f = Functions::new(world);
        f.data = Some(&CentreTables);
        nearest_usable_ring(&f, target, from).unwrap().0
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-5
    }

    /// 0x006A3060: a ring of crust id 0 (0x006A3092 JZ to 0x006A30FE) is centred on the creature's position (+0x120) plus the
    /// ring's offset (+0x24) times its orientation vector (+0x130), x, y and z (0x006A3103..0x006A313E).
    #[test]
    fn update_melee_ring_centre_0x006a3060_ring_0_is_the_position_plus_the_offset_along_the_orientation() {
        let mut world = World::default();
        let c = centred(
            &mut world,
            OFFSET_ROW,
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 1.0, 0.0),
            vec![],
        );
        let got = centre_of(&mut world, c, Vec3::new(1.0, 10.0, 3.0));
        assert!(near(got, Vec3::new(1.0, 2.0 + STORED_OFFSET, 3.0)), "{got:?}");
    }

    /// 0x006A3060: a ring of a nonzero crust id is centred on the world position of the creature's first node of that id
    /// (0x006A30A4..0x006A30F9, the node's transform of (0, 0, 0, 1)), not the creature's position; a ring 1 to 9 has no offset.
    #[test]
    fn update_melee_ring_centre_0x006a3060_a_crust_ring_is_centred_on_its_first_node() {
        let mut world = World::default();
        let nodes = vec![
            (41, Vec3::new(-5.0, 0.0, 1.0)),
            (HAND, Vec3::new(5.0, 0.0, 1.0)),
            (HAND, Vec3::new(9.0, 9.0, 9.0)),
        ];
        let c = centred(
            &mut world,
            HAND_ROW,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            nodes,
        );
        let got = centre_of(&mut world, c, Vec3::new(8.0, 8.0, 8.0));
        assert!(near(got, Vec3::new(5.0, 0.0, 1.0)), "{got:?}");
    }

    /// 0x006A3060: a ring of a nonzero crust id whose node the creature lacks (0x006A30C7 JZ to 0x006A30FE), or that has no
    /// nodes at all (0x006A30B1, 0x006A30BB), is centred on the creature's position.
    #[test]
    fn update_melee_ring_centre_0x006a3060_a_crust_ring_without_its_node_is_on_the_position() {
        let mut world = World::default();
        let at = Vec3::new(3.0, 4.0, 0.5);
        let other = centred(
            &mut world,
            HAND_ROW,
            at,
            Vec3::new(0.0, 1.0, 0.0),
            vec![(41, Vec3::new(9.0, 0.0, 0.0))],
        );
        assert!(near(centre_of(&mut world, other, Vec3::new(9.0, 0.0, 0.0)), at));
        let none = centred(&mut world, HAND_ROW, at, Vec3::new(0.0, 1.0, 0.0), vec![]);
        assert!(near(centre_of(&mut world, none, Vec3::new(9.0, 0.0, 0.0)), at));
    }

    /// 0x006A310B..0x006A312B: each of the orientation vector's three components is multiplied by the offset as stored, so a
    /// tilted, longer than unit orientation moves the centre up and further than the offset.
    #[test]
    fn update_melee_ring_centre_0x006a3060_takes_the_orientation_as_stored() {
        let mut world = World::default();
        let c = centred(
            &mut world,
            OFFSET_ROW,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 2.0, 1.0),
            vec![],
        );
        let got = centre_of(&mut world, c, Vec3::new(0.0, 10.0, 0.0));
        assert!(near(got, Vec3::new(0.0, 2.0 * STORED_OFFSET, STORED_OFFSET)), "{got:?}");
    }

    /// 0x006A313E stores the centre in the ring: a creature that moves, turns or whose nodes move after it keeps its centres
    /// until the function runs again (its callers 0x006AC4F9, 0x006AC54C, 0x006BD5F4), which makes them from where it stands then.
    #[test]
    fn update_melee_ring_centre_0x006a3060_the_centres_stay_until_made_again() {
        let mut world = World::default();
        let c = centred(
            &mut world,
            OFFSET_ROW,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            vec![],
        );
        let o = world.get_mut(c).unwrap();
        o.position = Vec3::new(10.0, 0.0, 0.0);
        o.orientation = Vec3::new(1.0, 0.0, 0.0);
        let from = Vec3::new(0.0, 10.0, 0.0);
        assert!(near(centre_of(&mut world, c, from), Vec3::new(0.0, STORED_OFFSET, 0.0)));
        update_melee_ring_centre(&mut world, c);
        assert!(near(
            centre_of(&mut world, c, from),
            Vec3::new(10.0 + STORED_OFFSET, 0.0, 0.0)
        ));

        let hand = centred(
            &mut world,
            HAND_ROW,
            Vec3::ZERO,
            Vec3::new(0.0, 1.0, 0.0),
            vec![(HAND, Vec3::new(5.0, 0.0, 0.0))],
        );
        world.get_mut(hand).unwrap().creature.crust_nodes = vec![(HAND, Vec3::new(7.0, 0.0, 0.0))];
        assert!(near(centre_of(&mut world, hand, from), Vec3::new(5.0, 0.0, 0.0)));
        update_melee_ring_centre(&mut world, hand);
        assert!(near(centre_of(&mut world, hand, from), Vec3::new(7.0, 0.0, 0.0)));
    }

    /// Fixture: apr_base rows for `CreateMeleeRings`: a wide creature, offsets past the limit either way, a ring 0 disabled
    /// whole, one UpdateAlways, and two with meleering rows.
    const WIDE_BODY: i32 = 20;
    const FAR_FORWARD: i32 = 21;
    const FAR_BACK: i32 = 22;
    const CLOSED: i32 = 23;
    const ALWAYS: i32 = 24;
    /// Fixture: rows 125 and 127 (126 missing, 128 without the row, 129 never reached).
    const HANDS: i32 = 30;
    /// Fixture: meleering rows that lack columns.
    const SPARSE: i32 = 31;
    /// Fixture: the wide creature's `PerSpace`, and every other row's.
    const WIDE: f32 = 0.5;
    const HUMAN: f32 = 0.35;
    /// Fixture: an offset past [`MOST_OFFSET`].
    const PAST_LIMIT: f32 = 2.0;
    /// Fixture: the meleering `Radius` values.
    const LEFT_RADIUS: f32 = 0.3;
    const RIGHT_RADIUS: f32 = 0.5;
    const SPARSE_RADIUS: f32 = 0.2;
    /// Fixture: [`SPARSE`]'s ring 0 arc.
    const SPARSE_START: f32 = 90.0;
    const SPARSE_END: f32 = 180.0;
    /// Fixture: the crust ids.
    const LEFT: i32 = 40;
    const RIGHT: i32 = 41;
    const NEVER: i32 = 42;

    struct BuildTables;

    impl crate::world::game::Data for BuildTables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if column != "CrustID" {
                return None;
            }
            match (table - TABLE_MELEERING, row) {
                (1, HANDS | SPARSE) => Some(LEFT),
                (3, HANDS | SPARSE) => Some(RIGHT),
                (5, HANDS | SPARSE) => Some(NEVER),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            if table == TABLE_APPEARANCE {
                return match (column, row) {
                    ("PerSpace", WIDE_BODY | HANDS | SPARSE) => Some(WIDE),
                    ("PerSpace", _) => Some(HUMAN),
                    ("MeleeRingOffset", FAR_FORWARD | HANDS) => Some(PAST_LIMIT),
                    ("MeleeRingOffset", FAR_BACK) => Some(-PAST_LIMIT),
                    ("MeleeRingDisabledEnd", CLOSED | HANDS) => Some(FULL_TURN),
                    ("MeleeRingDisabledStart", SPARSE) => Some(SPARSE_START),
                    ("MeleeRingDisabledEnd", SPARSE) => Some(SPARSE_END),
                    ("MeleeRingUpdateAlways", ALWAYS | SPARSE) => Some(1.0),
                    _ => None,
                };
            }
            match (table - TABLE_MELEERING, column, row) {
                (1, "Radius", HANDS) => Some(LEFT_RADIUS),
                (3, "Radius", HANDS) => Some(RIGHT_RADIUS),
                (3, "Radius", SPARSE) => Some(SPARSE_RADIUS),
                (1 | 3, "MeleeRingDisabledStart" | "MeleeRingDisabledEnd" | "MeleeRingUpdateAlways", HANDS) => {
                    Some(0.0)
                }
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            matches!(table - TABLE_MELEERING, 1 | 3 | 4 | 5).then_some(1)
        }
    }

    /// A creature of apr_base `row` at `at` facing +Y, with crust nodes `nodes`.
    fn built(world: &mut World, row: i32, at: Vec3, nodes: Vec<(i32, Vec3)>) -> u32 {
        let c = creature(world, at);
        let o = world.get_mut(c).unwrap();
        o.appearance = row;
        o.orientation = Vec3::new(0.0, 1.0, 0.0);
        o.creature.crust_nodes = nodes;
        c
    }

    fn with_build<T>(world: &mut World, run: impl FnOnce(&mut Functions<'_>) -> T) -> T {
        let mut f = Functions::new(world);
        f.data = Some(&BuildTables);
        run(&mut f)
    }

    /// 0x006AC3B0..0x006AC3C4: ring 0's radius is the creature's personal space (slot 0x9C) + 1.2, and `BuildPlaces` adds 0.1;
    /// an attacker stands at that radius less the 0.1 plus its own space.
    #[test]
    fn create_melee_rings_0x006ac2a0_ring_0_is_the_personal_space_wide() {
        let mut world = World::default();
        let t = built(&mut world, WIDE_BODY, Vec3::ZERO, vec![]);
        let a = built(&mut world, 0, Vec3::new(0.0, 5.0, 0.0), vec![]);
        let (radius, spot) = with_build(&mut world, |f| {
            let (_, r) = nearest_usable_ring(f, t, Vec3::new(0.0, 5.0, 0.0)).unwrap();
            (r, melee_ring_spot(f, a, t, true, &|_, _| Some(0.0)).unwrap())
        });
        assert!((radius - (WIDE + RING_EXTRA)).abs() < 1e-5, "{radius}");
        assert!(
            (spot.length() - (WIDE + RING_EXTRA - 0.1 + HUMAN)).abs() < 1e-4,
            "{spot:?}"
        );
    }

    /// 0x006AC346..0x006AC39E: ring 0's offset is `MeleeRingOffset` clamped to the limit (0x00C02204) either way, times the 0.6 at
    /// 0x00B0F500: the centre moves that far along the facing, and as an attacker the creature stands that much farther out.
    #[test]
    fn create_melee_rings_0x006ac2a0_ring_0_offset_is_clamped_then_scaled() {
        let mut world = World::default();
        let forward = built(&mut world, FAR_FORWARD, Vec3::ZERO, vec![]);
        let back = built(&mut world, FAR_BACK, Vec3::new(20.0, 0.0, 0.0), vec![]);
        let plain = built(&mut world, 0, Vec3::new(40.0, 0.0, 0.0), vec![]);
        let attacker = built(&mut world, FAR_FORWARD, Vec3::new(40.0, 5.0, 0.0), vec![]);
        let stored = MOST_OFFSET * OFFSET_SHARE;
        let (f_centre, b_centre, spot) = with_build(&mut world, |f| {
            (
                nearest_usable_ring(f, forward, Vec3::ZERO).unwrap().0,
                nearest_usable_ring(f, back, Vec3::ZERO).unwrap().0,
                melee_ring_spot(f, attacker, plain, true, &|_, _| Some(0.0)).unwrap(),
            )
        });
        assert!(near(f_centre, Vec3::new(0.0, stored, 0.0)), "{f_centre:?}");
        assert!(near(b_centre, Vec3::new(20.0, -stored, 0.0)), "{b_centre:?}");
        let out = apart(spot, Vec2::new(40.0, 0.0));
        assert!(
            (out - (HUMAN + RING_EXTRA - 0.1 + HUMAN + stored)).abs() < 1e-4,
            "{out}"
        );
    }

    /// 0x006AC2D8..0x006AC3ED: ring 0's arc and UpdateAlways come from the apr_base row, a column it lacks 0: a row whose arc is
    /// the whole circle has no usable ring and no place; a row with neither column is open. An UpdateAlways ring is kept and
    /// refreshed with nobody claiming it (`RefreshMeleeRing` 0x006AC583).
    #[test]
    fn create_melee_rings_0x006ac2a0_ring_0_arc_and_always_are_the_appearances() {
        let mut world = World::default();
        let closed = built(&mut world, CLOSED, Vec3::ZERO, vec![]);
        let open = built(&mut world, WIDE_BODY, Vec3::new(20.0, 0.0, 0.0), vec![]);
        let always = built(&mut world, ALWAYS, Vec3::new(40.0, 0.0, 0.0), vec![]);
        let a = built(&mut world, 0, Vec3::new(0.0, 5.0, 0.0), vec![]);
        with_build(&mut world, |f| {
            assert!(nearest_usable_ring(f, closed, Vec3::ZERO).is_none());
            assert!(melee_ring_spot(f, a, closed, true, &|_, _| Some(0.0)).is_none());
            assert!(nearest_usable_ring(f, open, Vec3::ZERO).is_some());
            refresh_melee_ring(f, always, Walls::Given(&RingWalls::open()));
            refresh_melee_ring(f, open, Walls::Given(&RingWalls::open()));
        });
        assert!(world.melee.by_target.contains_key(&always));
        assert!(!world.melee.by_target.contains_key(&open));
    }

    /// The ring of `t` centred on crust node `crust`, as `ring_geoms` places it.
    fn ring_on(world: &mut World, t: u32, crust: i32) -> Option<Geom> {
        with_build(world, |f| ring_geoms(f, t).into_iter().find(|g| g.data.crust == crust))
    }

    /// 0x006AC433..0x006AC4CF: a ring from `meleering`N's row: its radius `Radius` + 1.2 + 0.1, centred on its `CrustID` node
    /// with no offset (ring 0's offset, here past the limit, does not reach it); an attacker stands at that radius less the 0.1
    /// plus its own space from the node.
    #[test]
    fn create_melee_rings_0x006ac2a0_rings_1_to_9_are_the_meleering_rows() {
        let mut world = World::default();
        let left_at = Vec3::new(10.0, 0.0, 0.0);
        let t = built(&mut world, HANDS, Vec3::ZERO, vec![(LEFT, left_at)]);
        let from = Vec3::new(15.0, 0.0, 0.0);
        let a = built(&mut world, 0, from, vec![]);
        let ((centre, radius), spot) = with_build(&mut world, |f| {
            (
                nearest_usable_ring(f, t, from).unwrap(),
                melee_ring_spot(f, a, t, true, &|_, _| Some(0.0)).unwrap(),
            )
        });
        assert!(near(centre, left_at), "{centre:?}");
        assert!((radius - (LEFT_RADIUS + RING_EXTRA)).abs() < 1e-5, "{radius}");
        assert!(
            (apart(spot, left_at.xy()) - (LEFT_RADIUS + RING_EXTRA - 0.1 + HUMAN)).abs() < 1e-4,
            "{spot:?}"
        );
    }

    /// `CCCreature::GetStrikePoint` 0x006A4EA0: with no usable ring (`NearestUsableRing` null, 0x006A4ED8 `JZ`) the strike
    /// point is the creature's own position, from whichever side it is asked.
    #[test]
    fn get_strike_point_0x006a4ea0_without_a_usable_ring_is_the_position() {
        let mut world = World::default();
        let at = Vec3::new(3.0, 4.0, 5.0);
        let t = built(&mut world, CLOSED, at, vec![]);
        with_build(&mut world, |f| {
            for from in [Vec3::ZERO, Vec3::new(10.0, 4.0, 5.0), Vec3::new(3.0, -6.0, 0.0)] {
                assert_eq!(striking_point(f, t, from), at, "from {from:?}");
            }
        });
    }

    /// 0x006A4EDA..0x006A4EF3: a usable ring's centre replaces the position, so ring 0's offset along the facing (+Y here)
    /// moves the strike point off the creature, asked from either side.
    #[test]
    fn get_strike_point_0x006a4ea0_is_the_usable_rings_centre() {
        let mut world = World::default();
        let t = built(&mut world, FAR_FORWARD, Vec3::ZERO, vec![]);
        let centre = Vec3::new(0.0, MOST_OFFSET * OFFSET_SHARE, 0.0);
        with_build(&mut world, |f| {
            for from in [Vec3::new(0.0, 5.0, 0.0), Vec3::new(0.0, -5.0, 0.0)] {
                let got = striking_point(f, t, from);
                assert!(near(got, centre), "from {from:?}: {got:?}");
            }
        });
    }

    /// The ring is picked from the asked point (`NearestUsableRing` called with it, 0x006A4ED1): of two usable rings on the
    /// hands, asking from the left answers the left node and from the right the right node.
    #[test]
    fn get_strike_point_0x006a4ea0_takes_the_ring_nearest_the_asked_point() {
        let mut world = World::default();
        let (left_at, right_at) = (Vec3::new(10.0, 0.0, 0.0), Vec3::new(-10.0, 0.0, 0.0));
        let t = built(&mut world, HANDS, Vec3::ZERO, vec![(LEFT, left_at), (RIGHT, right_at)]);
        with_build(&mut world, |f| {
            let left = striking_point(f, t, Vec3::new(15.0, 0.0, 0.0));
            let right = striking_point(f, t, Vec3::new(-15.0, 0.0, 0.0));
            assert!(near(left, left_at), "{left:?}");
            assert!(near(right, right_at), "{right:?}");
        });
    }

    /// A ring disabled a full turn is not usable: asked from the creature's own place, where its closed ring 0 is centred, the
    /// strike point is still an open hand ring's centre, not the position.
    #[test]
    fn get_strike_point_0x006a4ea0_skips_a_ring_disabled_a_full_turn() {
        let mut world = World::default();
        let left_at = Vec3::new(10.0, 0.0, 0.0);
        let t = built(
            &mut world,
            HANDS,
            Vec3::ZERO,
            vec![(LEFT, left_at), (RIGHT, Vec3::new(-20.0, 0.0, 0.0))],
        );
        let got = with_build(&mut world, |f| striking_point(f, t, Vec3::ZERO));
        assert!(near(got, left_at), "{got:?}");
    }

    /// The object kinds that keep the base slot 29 (`CCObject::GetStrikePoint` 0x0069A090's inheritors).
    const BASE_STRIKE_KINDS: [crate::world::state::object::ObjectType; 7] = [
        crate::world::state::object::ObjectType::Item,
        crate::world::state::object::ObjectType::Trigger,
        crate::world::state::object::ObjectType::Waypoint,
        crate::world::state::object::ObjectType::Sound,
        crate::world::state::object::ObjectType::AreaOfEffect,
        crate::world::state::object::ObjectType::Projectile,
        crate::world::state::object::ObjectType::Store,
    ];

    /// An object of `kind` at `at`, built on an appearance row whose ring 0 sits far along its facing (+Y).
    fn base_object(world: &mut World, kind: crate::world::state::object::ObjectType, at: Vec3) -> u32 {
        let o = built(world, FAR_FORWARD, at, vec![]);
        world.get_mut(o).unwrap().kind = kind;
        o
    }

    /// `CCObject::GetStrikePoint` 0x0069A090 (0x0069A094..0x0069A0AB): the strike point of every kind that keeps the base
    /// slot 29 is its position, x, y and z (+0x120..+0x128).
    #[test]
    fn get_strike_point_0x0069a090_is_the_position() {
        let mut world = World::default();
        let at = Vec3::new(3.0, -4.0, 5.0);
        for kind in BASE_STRIKE_KINDS {
            let o = base_object(&mut world, kind, at);
            let got = with_build(&mut world, |f| striking_point(f, o, Vec3::new(1.0, 1.0, 1.0)));
            assert_eq!(got, at, "{kind:?}");
        }
    }

    /// 0x0069A090: the asked point (the second argument) is never read: the base strike point is the same from anywhere.
    #[test]
    fn get_strike_point_0x0069a090_ignores_the_asked_point() {
        let mut world = World::default();
        let at = Vec3::new(7.0, 2.0, -1.0);
        let o = base_object(&mut world, crate::world::state::object::ObjectType::Waypoint, at);
        with_build(&mut world, |f| {
            for from in [Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), Vec3::new(-5.0, 9.0, 3.0), at] {
                assert_eq!(striking_point(f, o, from), at, "from {from:?}");
            }
        });
    }

    /// 0x0069A094..0x0069A0A5 read only the position: no melee ring offset along the facing is added, though the same
    /// appearance row moves a creature's strike point off its position (`CCCreature::GetStrikePoint` 0x006A4EA0).
    #[test]
    fn get_strike_point_0x0069a090_adds_no_ring_offset() {
        let mut world = World::default();
        let creature_at = Vec3::new(0.0, 0.0, 0.0);
        let c = built(&mut world, FAR_FORWARD, creature_at, vec![]);
        let item_at = Vec3::new(20.0, 0.0, 0.0);
        let item = base_object(&mut world, crate::world::state::object::ObjectType::Item, item_at);
        let (creature_point, item_point) = with_build(&mut world, |f| {
            (
                striking_point(f, c, Vec3::new(0.0, 5.0, 0.0)),
                striking_point(f, item, Vec3::new(20.0, 5.0, 0.0)),
            )
        });
        assert!(!near(creature_point, creature_at), "{creature_point:?}");
        assert_eq!(item_point, item_at);
    }

    /// 0x006AC409: a table the install lacks (126) is skipped and the loop goes on: the next table's row (127) still makes its
    /// ring, on its own node with its own radius.
    #[test]
    fn create_melee_rings_0x006ac2a0_a_missing_table_is_skipped() {
        let mut world = World::default();
        let right_at = Vec3::new(-10.0, 0.0, 0.0);
        let t = built(&mut world, HANDS, Vec3::ZERO, vec![(RIGHT, right_at)]);
        let from = Vec3::new(-15.0, 0.0, 0.0);
        let b = built(&mut world, 0, from, vec![]);
        let ((centre, radius), spot) = with_build(&mut world, |f| {
            (
                nearest_usable_ring(f, t, from).unwrap(),
                melee_ring_spot(f, b, t, true, &|_, _| Some(0.0)).unwrap(),
            )
        });
        assert!(near(centre, right_at), "{centre:?}");
        assert!((radius - (RIGHT_RADIUS + RING_EXTRA)).abs() < 1e-5, "{radius}");
        assert!(
            (apart(spot, right_at.xy()) - (RIGHT_RADIUS + RING_EXTRA - 0.1 + HUMAN)).abs() < 1e-4,
            "{spot:?}"
        );
    }

    /// 0x006AC42D: a table whose row has no `CrustID` (128) ends the rings: the table after it (129), which has the row, is
    /// never read, so no ring is on its node.
    #[test]
    fn create_melee_rings_0x006ac2a0_a_row_without_a_crust_id_ends_the_rings() {
        let mut world = World::default();
        let never_at = Vec3::new(0.0, 30.0, 0.0);
        let nodes = vec![
            (LEFT, Vec3::new(10.0, 0.0, 0.0)),
            (RIGHT, Vec3::new(-10.0, 0.0, 0.0)),
            (NEVER, never_at),
        ];
        let t = built(&mut world, HANDS, Vec3::ZERO, nodes);
        let (centre, _) = with_build(&mut world, |f| nearest_usable_ring(f, t, never_at).unwrap());
        assert!(!near(centre, never_at), "{centre:?}");
        assert!(ring_on(&mut world, t, NEVER).is_none());
        assert!(ring_on(&mut world, t, RIGHT).is_some());
    }

    /// 0x006AC438..0x006AC481: rings 1 to 9 read `Radius`, the arc's ends and UpdateAlways into ring 0's locals, never cleared: a
    /// column a row lacks keeps the ring before's value, ring 0's personal space for the radius.
    #[test]
    fn create_melee_rings_0x006ac2a0_a_missing_column_keeps_the_ring_befores() {
        let mut world = World::default();
        let t = built(&mut world, SPARSE, Vec3::ZERO, vec![]);
        let first = ring_on(&mut world, t, LEFT).unwrap();
        let second = ring_on(&mut world, t, RIGHT).unwrap();
        for g in [&first, &second] {
            let d = g.data;
            assert_eq!((d.start, d.end, d.always), (SPARSE_START, SPARSE_END, true));
        }
        assert!(
            (first.radius - (WIDE + RING_EXTRA)).abs() < 1e-5,
            "the first keeps ring 0's space"
        );
        assert!((second.radius - (SPARSE_RADIUS + RING_EXTRA)).abs() < 1e-5);
    }

    /// 0x006AC4E1..0x006AC501: every ring's centre is made from the creature as it stands when its rings are made: one never
    /// made since is placed where it stands now, ring 0 on its position and a crust ring on its node as they are.
    #[test]
    fn create_melee_rings_0x006ac2a0_every_centre_is_made_from_where_it_stands() {
        let mut world = World::default();
        let t = built(&mut world, HANDS, Vec3::ZERO, vec![(LEFT, Vec3::new(10.0, 0.0, 0.0))]);
        let o = world.get_mut(t).unwrap();
        o.position = Vec3::new(1.0, 1.0, 0.0);
        o.creature.crust_nodes = vec![(LEFT, Vec3::new(11.0, 1.0, 0.0))];
        let own = ring_on(&mut world, t, 0).unwrap();
        let hand = ring_on(&mut world, t, LEFT).unwrap();
        assert!(near(own.centre, Vec3::new(1.0, 1.0 + MOST_OFFSET * OFFSET_SHARE, 0.0)));
        assert!(near(hand.centre, Vec3::new(11.0, 1.0, 0.0)));
    }

    /// 0x006AC2B4: the old rings are dropped and made anew, so the rings are the ones of the appearance the creature has now.
    #[test]
    fn create_melee_rings_0x006ac2a0_the_rings_are_made_anew_from_the_appearance() {
        let mut world = World::default();
        let t = built(&mut world, WIDE_BODY, Vec3::ZERO, vec![]);
        let from = Vec3::new(0.0, 5.0, 0.0);
        let (_, wide) = with_build(&mut world, |f| nearest_usable_ring(f, t, from).unwrap());
        world.get_mut(t).unwrap().appearance = 0;
        let (_, human) = with_build(&mut world, |f| nearest_usable_ring(f, t, from).unwrap());
        assert!((wide - (WIDE + RING_EXTRA)).abs() < 1e-5, "{wide}");
        assert!((human - (HUMAN + RING_EXTRA)).abs() < 1e-5, "{human}");
    }

    /// A target at the origin whose ring an attacker from the north has claimed, so `RefreshMeleeRing` keeps it.
    fn claimed_target(world: &mut World) -> u32 {
        let target = creature(world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(world, Vec3::new(0.0, 5.0, 0.0));
        spot(world, a, target, &|_| true).unwrap();
        target
    }

    fn refresh_open(world: &mut World, owner: u32) {
        refresh_melee_ring(&mut Functions::new(world), owner, Walls::Given(&RingWalls::open()));
    }

    /// 0x006AC51F, CALL 0x006AC54C: a creature whose visible byte (+0x1AC) is clear has its centres made again from where it
    /// stands; a shown one's are left as they were (the client update's, 0x006BD5F4).
    #[test]
    fn refresh_melee_ring_0x006ac510_remakes_the_centres_only_of_a_hidden_creature() {
        let mut world = World::default();
        let target = claimed_target(&mut world);
        update_melee_ring_centre(&mut world, target);
        world.get_mut(target).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        refresh_open(&mut world, target);
        let centre = |w: &mut World| nearest_usable_ring(&Functions::new(w), target, Vec3::ZERO).unwrap().0;
        assert!(near(centre(&mut world), Vec3::ZERO), "shown: the centre stays");
        world.get_mut(target).unwrap().scene = crate::world::objects::scene::Scene::gone();
        refresh_open(&mut world, target);
        assert!(
            near(centre(&mut world), Vec3::new(10.0, 0.0, 0.0)),
            "hidden: made where it stands"
        );
    }

    /// 0x006AC8DE..0x006AC971: the walk over the perceived set (ascending ids) ends at the owner's own id (0x006AC908 JZ
    /// 0x006AC98B): a body with an id below the owner's is marked, one above it is not.
    #[test]
    fn refresh_melee_ring_0x006ac510_the_owners_own_id_ends_the_walk() {
        let mut world = World::default();
        let low = creature(&mut world, Vec3::new(1.8, 0.0, 0.0));
        let target = claimed_target(&mut world);
        let high = creature(&mut world, Vec3::new(-1.8, 0.0, 0.0));
        assert!(low < target && target < high);
        world
            .get_mut(target)
            .unwrap()
            .creature
            .perception
            .replace([low, target, high]);
        refresh_open(&mut world, target);
        assert_eq!(creatures_in_ring(&world, target, 0.0, 359.99, false, 0), [low]);
        // Without its own id in the set, both are walked.
        world.get_mut(target).unwrap().creature.perception.replace([low, high]);
        refresh_open(&mut world, target);
        let mut both = creatures_in_ring(&world, target, 0.0, 359.99, false, 0);
        both.sort_unstable();
        assert_eq!(both, [low, high]);
    }

    /// 0x006AC91E JZ 0x006AC95E: a perceived id that names no creature (a placeable, an id no object has) is passed over and
    /// the walk goes on to the next.
    #[test]
    fn refresh_melee_ring_0x006ac510_skips_an_id_that_is_no_creature() {
        let mut world = World::default();
        let area = world.get(world.hero()).unwrap().area;
        let chest = world.add(ObjectType::Placeable, "p", "p", area, Vec3::new(1.8, 0.0, 0.0));
        let target = claimed_target(&mut world);
        let body = creature(&mut world, Vec3::new(-1.8, 0.0, 0.0));
        let missing = (1..u32::MAX).find(|id| world.get(*id).is_none()).unwrap();
        let mut perceived = vec![chest, missing, body];
        perceived.sort_unstable();
        world
            .get_mut(target)
            .unwrap()
            .creature
            .perception
            .replace(perceived.into_iter().filter(|&i| i != target).collect::<Vec<u32>>());
        refresh_open(&mut world, target);
        assert_eq!(creatures_in_ring(&world, target, 0.0, 359.99, false, 0), [body]);
    }

    /// 0x006AC920..0x006AC959: a body is marked at its position (+0x120) with its own personal space (slot 0x9C): a wider body
    /// at the same place covers more of the ring's places.
    #[test]
    fn refresh_melee_ring_0x006ac510_marks_a_body_with_its_own_space() {
        let covered = |row: i32| {
            let mut world = World::default();
            let target = of_row(&mut world, PLAIN_ROW, Vec3::ZERO);
            let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
            ask(&mut world, a, target, true).unwrap();
            let body = of_row(&mut world, row, Vec3::new(1.8, 0.0, 0.0));
            world.get_mut(target).unwrap().creature.perception.replace([body]);
            let mut f = Functions::new(&mut world);
            f.data = Some(&SPOT_TABLES);
            refresh_melee_ring(&mut f, target, Walls::Given(&RingWalls::open()));
            world.melee.by_target[&target][0]
                .body
                .iter()
                .filter(|b| **b == body)
                .count()
        };
        let (narrow, wide) = (covered(PLAIN_ROW), covered(WIDE_ROW));
        assert!(narrow > 0 && wide > narrow, "{narrow} {wide}");
    }

    /// The near-only marks of `target`'s ring 0.
    fn near_marks(world: &World, target: u32) -> [bool; PLACES] {
        world.melee.by_target[&target][0].near
    }

    /// `RefreshMeleeRing` (0x006AC510) over the walk grid of the owner's area: where the area has none, `CircleClear` and
    /// `TriangleClear` answer 0 (0x00A46FE0, 0x00A4720E: no entry in the area's grid map), so every open place is near-only;
    /// on an open grid none is.
    #[test]
    fn refresh_melee_ring_0x006ac510_a_ring_in_an_area_with_no_walk_grid_is_near_only_all_round() {
        let mut world = World::default();
        // In the middle of a 20 m grid's ground, so the whole ring is on it.
        let target = creature(&mut world, Vec3::new(10.0, 10.0, 0.0));
        let a = creature(&mut world, Vec3::new(10.0, 15.0, 0.0));
        spot(&mut world, a, target, &|_| true).unwrap();
        refresh_melee_ring(&mut Functions::new(&mut world), target, Walls::WalkGrid);
        assert!(near_marks(&world, target).iter().all(|&near| near), "no grid");
        let area = world.get(target).unwrap().area;
        world.set_walk_grid(
            area,
            crate::ai::pathfinding::grid::WalkGrid::test_grid(vec![0u8; 1600], 40),
            std::sync::Arc::new(crate::world::objects::walk_patch::test_types::OneType::default()),
        );
        refresh_melee_ring(&mut Functions::new(&mut world), target, Walls::WalkGrid);
        assert!(near_marks(&world, target).iter().all(|&near| !near), "an open grid");
    }

    /// 0x006AC659 not taken, 0x006AC76B..0x006AC77D: with the ring not clear each open place's mark is what its own triangle
    /// says, set where `TriangleClear` is false and taken off where it is true: a wall on the east marks the east half, and
    /// once the wall is on the west instead the east marks are gone and the west half is marked.
    #[test]
    fn refresh_melee_ring_0x006ac510_a_place_is_near_only_exactly_while_its_wedge_is_not_clear() {
        let mut world = World::default();
        let target = claimed_target(&mut world);
        let ring_clear = |_: Vec2, _: f32| false;
        let east_wall = |t: [Vec2; 3]| t.iter().all(|p| p.x <= 0.2);
        let west_wall = |t: [Vec2; 3]| t.iter().all(|p| p.x >= -0.2);
        let mut refresh = |wedge_clear: &dyn Fn([Vec2; 3]) -> bool| {
            let walls = RingWalls {
                ring_clear: &ring_clear,
                wedge_clear,
                cell_height: &|_| 0.0,
            };
            refresh_melee_ring(&mut Functions::new(&mut world), target, Walls::Given(&walls));
            near_marks(&world, target)
        };
        // Places 0 to 19 are the bearings 0 to 180, the east.
        let east = refresh(&east_wall);
        assert!(
            east[..20].iter().all(|n| *n) && east[20..].iter().all(|n| !*n),
            "{east:?}"
        );
        let west = refresh(&west_wall);
        assert!(
            west[..20].iter().all(|n| !*n) && west[20..].iter().all(|n| *n),
            "{west:?}"
        );
    }

    /// 0x006AC659 taken, CALL 0x006AC79C: where the whole ring is clear every near-only mark is taken off
    /// (`ClearNearOnly`), and no place's triangle is asked: one that would answer "not clear" marks nothing.
    #[test]
    fn refresh_melee_ring_0x006ac510_a_clear_ring_loses_every_near_only_mark() {
        let mut world = World::default();
        let target = claimed_target(&mut world);
        let no_wedge = |_: [Vec2; 3]| false;
        let mut refresh = |clear: bool| {
            let ring_clear = move |_: Vec2, _: f32| clear;
            let walls = RingWalls {
                ring_clear: &ring_clear,
                wedge_clear: &no_wedge,
                cell_height: &|_| 0.0,
            };
            refresh_melee_ring(&mut Functions::new(&mut world), target, Walls::Given(&walls));
            near_marks(&world, target)
        };
        assert!(refresh(false).iter().all(|n| *n));
        assert!(refresh(true).iter().all(|n| !*n));
    }

    /// The places of `target`'s ring 0 whose `field` is `who`.
    fn held_by(world: &World, target: u32, who: u32, field: fn(&Ring) -> [u32; PLACES]) -> Vec<usize> {
        // A target whose rings a refresh emptied is not kept: its places are all nobody's.
        let ring = world
            .melee
            .by_target
            .get(&target)
            .map_or_else(Ring::default, |r| r[0].clone());
        field(&ring)
            .iter()
            .enumerate()
            .filter(|(_, h)| **h == who)
            .map(|(p, _)| p)
            .collect()
    }

    /// `MeleeRing::ClearClaimMargin` 0x007CB1C0 (0x007CB1D4, 0x007CB1ED), from `ReleaseClaim` 0x007CC000: the released
    /// attacker's margin (two places beyond each end of its run 39 to 1: 37, 38, 2, 3) goes back to nobody, every place.
    #[test]
    fn clear_claim_margin_frees_every_margin_place_of_the_id() {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::ZERO);
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
        ask(&mut world, a, target, true).unwrap();
        let margin = |r: &Ring| r.margin;
        assert_eq!(held_by(&world, target, a, margin), [2, 3, 37, 38]);
        world.melee.release(a, Some(target));
        assert!(held_by(&world, target, a, margin).is_empty());
        assert_eq!(held_by(&world, target, OBJECT_INVALID, margin).len(), PLACES);
    }

    /// 0x007CB1D7: a margin another attacker holds is not the id's and stays: one due east (run 9 to 11, margin 7, 8, 12,
    /// 13) keeps its margin when the one due north is released.
    #[test]
    fn clear_claim_margin_leaves_another_attackers_margin() {
        let mut world = World::default();
        let target = of_row(&mut world, PLAIN_ROW, Vec3::ZERO);
        let a = of_row(&mut world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
        let b = of_row(&mut world, PLAIN_ROW, Vec3::new(5.0, 0.0, 0.0));
        ask(&mut world, a, target, true).unwrap();
        ask(&mut world, b, target, true).unwrap();
        let margin = |r: &Ring| r.margin;
        assert_eq!(held_by(&world, target, b, margin), [7, 8, 12, 13]);
        world.melee.release(a, Some(target));
        assert!(held_by(&world, target, a, margin).is_empty());
        assert_eq!(held_by(&world, target, b, margin), [7, 8, 12, 13]);
    }

    /// 0x007CB1ED is the only store, to +0x1C: the id's body and guard marks are not its to clear, so an attacker that is also
    /// a perceived body on the ring keeps them through its release (another claimant, due south, keeps the ring in use).
    #[test]
    fn clear_claim_margin_leaves_the_ids_body_and_guard_marks() {
        let mut world = World::default();
        let target = claimed_target(&mut world);
        let a = world.melee.holders(target, 0)[0].0;
        let other = creature(&mut world, Vec3::new(0.0, -5.0, 0.0));
        spot(&mut world, other, target, &|_| true).unwrap();
        world.get_mut(a).unwrap().position = Vec3::new(-1.8, 0.0, 0.0);
        world.get_mut(target).unwrap().creature.perception.replace([a]);
        refresh_open(&mut world, target);
        let (body, guard) = (|r: &Ring| r.body, |r: &Ring| r.guard);
        let (bodies, guards) = (held_by(&world, target, a, body), held_by(&world, target, a, guard));
        assert!(!bodies.is_empty() && !guards.is_empty(), "{bodies:?} {guards:?}");
        world.melee.release(a, Some(target));
        assert!(held_by(&world, target, a, |r| r.margin).is_empty());
        assert_eq!(held_by(&world, target, a, body), bodies);
        assert_eq!(held_by(&world, target, a, guard), guards);
    }

    /// A target with two claimants on its ring 0: `a` due north (run 39, 0, 1) and `b` due east (run 9, 10, 11).
    fn two_claimants(world: &mut World) -> (u32, u32, u32) {
        let target = of_row(world, PLAIN_ROW, Vec3::ZERO);
        let a = of_row(world, PLAIN_ROW, Vec3::new(0.0, 5.0, 0.0));
        let b = of_row(world, PLAIN_ROW, Vec3::new(5.0, 0.0, 0.0));
        ask(world, a, target, true).unwrap();
        ask(world, b, target, true).unwrap();
        (target, a, b)
    }

    /// `MeleeRing::ReleaseClaim` 0x007CC000 (0x007CC020, the store at 0x007CC039, the loop to the count at 0x007CC046): every
    /// place whose claim (+0x18) is the id goes back to nobody, the whole run 39, 0, 1 across the ring's wrap.
    #[test]
    fn release_claim_0x007cc000_frees_every_claimed_place_of_the_id() {
        let mut world = World::default();
        let (target, a, _) = two_claimants(&mut world);
        let claim = |r: &Ring| r.claim;
        assert_eq!(held_by(&world, target, a, claim), [0, 1, 39]);
        world.melee.release(a, Some(target));
        assert!(held_by(&world, target, a, claim).is_empty());
        for p in [0, 1, 39] {
            assert!(
                held_by(&world, target, OBJECT_INVALID, claim).contains(&p),
                "place {p} nobody's"
            );
        }
    }

    /// 0x007CC023: a claim another id holds is not written: the one due east keeps its run 9, 10, 11 through the release of
    /// the one due north, and no other place changes hands.
    #[test]
    fn release_claim_0x007cc000_leaves_another_attackers_claim() {
        let mut world = World::default();
        let (target, a, b) = two_claimants(&mut world);
        let claim = |r: &Ring| r.claim;
        world.melee.release(a, Some(target));
        assert_eq!(held_by(&world, target, b, claim), [9, 10, 11]);
        assert_eq!(held_by(&world, target, OBJECT_INVALID, claim).len(), PLACES - 3);
    }

    /// `ListRemoveValue` 0x00745230 on the claimant list (+0x30, CALL at 0x007CC056): the released id is no claimant any
    /// more and the other stays; releasing that last one leaves the ring with no claimant.
    #[test]
    fn release_claim_0x007cc000_takes_the_id_off_the_claimants() {
        let mut world = World::default();
        let (target, a, b) = two_claimants(&mut world);
        world.melee.release(a, Some(target));
        let left: Vec<u32> = world.melee.holders(target, 0).iter().map(|(h, _)| *h).collect();
        assert_eq!(left, [b]);
        world.melee.release(b, Some(target));
        assert!(world.melee.holders(target, 0).is_empty());
    }

    /// 0x007CC000 for an id that holds nothing: neither loop matches (0x007CC023, 0x007CB1D7) and `ListRemoveValue` finds
    /// nothing, so the ring's claims, margins and claimants are as they were.
    #[test]
    fn release_claim_0x007cc000_of_an_id_holding_nothing_changes_nothing() {
        let mut world = World::default();
        let (target, a, b) = two_claimants(&mut world);
        let stranger = of_row(&mut world, PLAIN_ROW, Vec3::new(-5.0, 0.0, 0.0));
        let (claim, margin) = (|r: &Ring| r.claim, |r: &Ring| r.margin);
        let snapshot =
            |w: &World| [a, b, OBJECT_INVALID].map(|h| (held_by(w, target, h, claim), held_by(w, target, h, margin)));
        let before = (snapshot(&world), world.melee.holders(target, 0));
        world.melee.release(stranger, Some(target));
        assert_eq!((snapshot(&world), world.melee.holders(target, 0)), before);
    }

    /// A ring's data with the disabled arc `start` to `end` (degrees from the facing), as `MarkDisabledArc` reads +0x1C, +0x20.
    fn arc(start: f32, end: f32) -> RingData {
        RingData {
            space: 0.5,
            offset: 0.0,
            start,
            end,
            always: false,
            crust: 0,
        }
    }

    /// The places closed in `disabled`, ascending.
    fn closed(disabled: [bool; PLACES]) -> Vec<usize> {
        (0..PLACES).filter(|&p| disabled[p]).collect()
    }

    /// `MeleeRing::MarkDisabledArc` 0x007CB240 (0x007CB280..0x007CB2A4): the first place is floor(wrap360(start + facing) / 9),
    /// so the arc turns with the owner: 0 to 20 closes 0, 1, 2 facing bearing 0 and 10, 11, 12 facing bearing 90.
    #[test]
    fn mark_disabled_arc_starts_at_the_facing_plus_the_start() {
        assert_eq!(closed(disabled_places(&arc(0.0, 20.0), 0.0)), [0, 1, 2]);
        assert_eq!(closed(disabled_places(&arc(0.0, 20.0), 90.0)), [10, 11, 12]);
        assert_eq!(closed(disabled_places(&arc(45.0, 65.0), 0.0)), [5, 6, 7]);
        // A start of 4.5 floors into place 0.
        assert_eq!(closed(disabled_places(&arc(4.5, 22.5), 0.0)), [0, 1]);
    }

    /// 0x007CB264, 0x007CB275: the count is ceil(ArcLength / 9): 18 degrees is 2 places, 18.5 reaches into a third; an end
    /// below the start wraps clockwise through 360 (350 to 10 is 20 degrees, 3 places).
    #[test]
    fn mark_disabled_arc_closes_the_span_ceiled_to_places() {
        assert_eq!(closed(disabled_places(&arc(0.0, 18.0), 0.0)), [0, 1]);
        assert_eq!(closed(disabled_places(&arc(0.0, 18.5), 0.0)), [0, 1, 2]);
        assert_eq!(closed(disabled_places(&arc(0.0, 1.0), 0.0)), [0]);
        assert_eq!(
            closed(disabled_places(&arc(180.0, 0.0), 0.0)),
            (20..PLACES).collect::<Vec<_>>()
        );
        assert_eq!(closed(disabled_places(&arc(350.0, 10.0), 180.0)).len(), 3);
    }

    /// 0x007CB2BA, `WrapPlaceIndex` 0x007CAFF0: an arc running past bearing 360 goes on from place 0: 27 degrees from 342
    /// closes 38, 39, 0; 350 to 10 facing 0 closes 38, 39, 0 too, as 40 wraps to 0.
    #[test]
    fn mark_disabled_arc_wraps_past_the_last_place() {
        assert_eq!(closed(disabled_places(&arc(0.0, 27.0), 342.0)), [0, 38, 39]);
        assert_eq!(closed(disabled_places(&arc(350.0, 10.0), 0.0)), [0, 38, 39]);
        // The start plus the facing is wrapped first (`WrapAngle` 0x007CB295): 300 + 90 is 30, place 3.
        assert_eq!(closed(disabled_places(&arc(300.0, 318.0), 90.0)), [3, 4]);
    }

    /// `ClearDisabled` 0x007CB180 first (0x007CB247): the arc is marked afresh, so under a new facing the places the old one
    /// closed are open, only the new arc's closed.
    #[test]
    fn mark_disabled_arc_marks_afresh_each_time() {
        let data = arc(0.0, 27.0);
        assert_eq!(closed(disabled_places(&data, 0.0)), [0, 1, 2]);
        assert_eq!(closed(disabled_places(&data, 180.0)), [20, 21, 22]);
        assert_eq!(closed(disabled_places(&data, 0.0)), [0, 1, 2]);
    }

    /// 0x007CB27C..0x007CB27E: a zero span (start equal to end) is a count of 0 and closes nothing, under any facing.
    #[test]
    fn mark_disabled_arc_zero_span_closes_nothing() {
        assert!(closed(disabled_places(&arc(45.0, 45.0), 0.0)).is_empty());
        assert!(closed(disabled_places(&arc(0.0, 0.0), 123.0)).is_empty());
    }

    /// 0x007CB2AE..0x007CB2DA: a span of 360 or more is not refused here; its count, 40 or more, closes every place.
    #[test]
    fn mark_disabled_arc_full_turn_closes_every_place() {
        assert_eq!(closed(disabled_places(&arc(0.0, 360.0), 0.0)).len(), PLACES);
        assert_eq!(closed(disabled_places(&arc(10.0, 400.0), 77.0)).len(), PLACES);
    }

    /// 0x007CB2AB..0x007CB2B0: the end is the first place plus the count in 32 bits, compared unsigned. A start more than a
    /// turn past the end is a negative span (369 to 0 is -9 degrees), a count of -1, 0xFFFFFFFF: from place 1 the end wraps
    /// to 0, below the first place, and nothing is closed; from place 0 the end is 0xFFFFFFFF and the walk closes every place.
    #[test]
    fn mark_disabled_arc_end_is_a_32_bit_sum_compared_unsigned() {
        assert_eq!(ceil_to_place(arc_length(369.0, 0.0)), u32::MAX);
        assert!(closed(disabled_places(&arc(369.0, 0.0), 0.0)).is_empty());
        assert_eq!(closed(disabled_places(&arc(369.0, 0.0), -5.0)).len(), PLACES);
    }

    /// The full-turn refusal is `MeleeRing::Claim`'s own (0x007CC2B0 `ArcLength < 360`), not the arc's: the same open ring
    /// claims with no arc and answers false at once with a 360-degree one.
    #[test]
    fn mark_disabled_arc_full_turn_ring_is_refused_by_the_claim() {
        let ar = arc(0.0, 0.0);
        let try_claim = |data: RingData| {
            let g = Geom {
                centre: Vec3::ZERO,
                radius: ring_radius(0.5),
                data,
            };
            let mut ring = Ring::default();
            claim_in_ring(&mut ring, &g, 0.0, 9, Vec3::new(0.0, 5.0, 0.0), &ar, true, &|_| {
                Some(0.0)
            })
        };
        assert!(try_claim(arc(0.0, 0.0)).is_some());
        assert!(try_claim(arc(0.0, 360.0)).is_none());
    }

    /// `RefreshMeleeRing` 0x006AC510 marks the near-only places after the arc: a closed place keeps its old mark. A full turn
    /// closes every place, so none is marked afresh; an infinite span is `CeilToPlace` 0 (0x007CAE80), closing none, so each
    /// place a wall cuts is marked.
    #[test]
    fn mark_disabled_arc_closed_places_keep_their_near_marks() {
        let walled = RingWalls {
            ring_clear: &|_, _| false,
            wedge_clear: &|_| false,
            cell_height: &|_| 0.0,
        };
        let near_after = |data: RingData| {
            let g = Geom {
                centre: Vec3::ZERO,
                radius: ring_radius(0.5),
                data,
            };
            let mut ring = Ring::default();
            mark_near(&mut ring, &g, 0.0, &walled);
            ring.near
        };
        assert!(near_after(arc(0.0, 360.0)).iter().all(|n| !*n));
        assert!(near_after(arc(0.0, f32::INFINITY)).iter().all(|n| *n));
        let part = near_after(arc(0.0, 27.0));
        assert!(part[..3].iter().all(|n| !*n) && part[3..].iter().all(|n| *n));
    }

    /// The unit vector on `degrees` clockwise from +Y.
    fn on_bearing(degrees: f32) -> Vec2 {
        let a = degrees.to_radians();
        Vec2::new(a.sin(), a.cos())
    }

    /// `MeleeRing::PlaceMiddle` 0x007CB620 adds the ring's centre to each vertex (`Vector4f::Add` 0x00A38A20, CALL 0x007CB650
    /// and 0x007CB672): the middle is in the world, the centre plus the chord's middle, at the centre's own height.
    #[test]
    fn place_middle_is_in_the_world() {
        let centre = Vec3::new(10.0, 20.0, 3.0);
        let radius = 2.0;
        let middle = place_middle(centre, radius, 0);
        let expected = Vec2::new(10.0, 20.0) + on_bearing(4.5) * (radius * 4.5_f32.to_radians().cos());
        assert!((middle.xy() - expected).length() < 1e-5, "{middle:?}");
        assert_eq!(middle.z, 3.0);
        let at_origin = place_middle(Vec3::ZERO, radius, 0);
        assert!((middle.xy() - Vec2::new(10.0, 20.0) - at_origin.xy()).length() < 1e-5);
    }

    /// 0x007CB690, `Vector3::DivideScalar` 0x007CB699: the middle is half the two vertices' sum, inside the circle at radius
    /// times cos 4.5 degrees, on the place's middle bearing 9i + 4.5.
    #[test]
    fn place_middle_is_halfway_between_the_vertices() {
        let radius = 3.0;
        let inward = radius * (STEP / 2.0).to_radians().cos();
        for place in [0, 1, 10, 20, 27] {
            let middle = place_middle(Vec3::ZERO, radius, place).xy();
            let expected = on_bearing(place as f32 * STEP + STEP / 2.0) * inward;
            assert!((middle - expected).length() < 1e-5, "place {place}: {middle:?}");
            let (a, b) = (
                vertex_direction(place as f32 * STEP) * radius,
                vertex_direction((place + 1) as f32 * STEP) * radius,
            );
            assert!((middle - (a + b) * 0.5).length() < 1e-6, "place {place}");
        }
    }

    /// 0x007CB632, 0x007CB655: a place's own vertex pair; the last place's second is vertex 0 (`BuildPlaces` 0x007CB5DD), so
    /// its middle is on bearing 355.5, built from vertex 0 and not a vertex at 360 degrees.
    #[test]
    fn place_middle_of_the_last_place_ends_at_vertex_zero() {
        let radius = 2.5;
        let middle = place_middle(Vec3::ZERO, radius, PLACES - 1);
        let expected = on_bearing(355.5) * (radius * 4.5_f32.to_radians().cos());
        assert!((middle.xy() - expected).length() < 1e-5, "{middle:?}");
        let v39 = (vertex_direction((PLACES - 1) as f32 * STEP) * radius).extend(0.0);
        let v0 = (vertex_direction(0.0) * radius).extend(0.0);
        let exe = (v39 + v0).divide_scalar(2.0);
        assert_eq!(middle.x.to_bits(), exe.x.to_bits());
        assert_eq!(middle.y.to_bits(), exe.y.to_bits());
    }

    /// 0x007CB650, 0x007CB672, 0x007CB690: the vertices are level about the centre, so each world vertex has the centre's z
    /// and half their sum is the centre's own height, for every place and whether the ring is above or below the ground.
    #[test]
    fn place_middle_is_at_the_centres_height() {
        for z in [0.0, 12.5, -8.0] {
            for place in [0, 13, PLACES - 1] {
                let middle = place_middle(Vec3::new(1.0, -2.0, z), 2.0, place);
                assert_eq!(middle.z, z, "place {place}");
            }
        }
    }

    /// The vertices carry the ring's stored radius (`BuildPlaces` 0x007CB4E6..0x007CB504), so the middle lies radius times
    /// cos 4.5 degrees from the centre: twice the radius, twice as far, on the same bearing.
    #[test]
    fn place_middle_is_as_far_out_as_the_radius_takes_it() {
        let centre = Vec3::new(-6.0, 4.0, 1.0);
        let chord = (STEP / 2.0).to_radians().cos();
        for place in [0, 15, 32] {
            let near = place_middle(centre, 1.5, place) - centre;
            let far = place_middle(centre, 3.0, place) - centre;
            assert!((near.length() - 1.5 * chord).abs() < 1e-5, "place {place}: {near:?}");
            assert!((far.length() - 3.0 * chord).abs() < 1e-5, "place {place}: {far:?}");
            assert!((far.xy() - near.xy() * 2.0).length() < 1e-5, "place {place}");
        }
    }

    /// `MeleeRing::PlaceDirection` 0x007CB6B0: the middle less the centre, normalised, is the unit vector on bearing 9i + 4.5
    /// wherever the ring stands and whatever its radius.
    #[test]
    fn place_direction_is_the_middles_bearing_wherever_the_centre_is() {
        for centre in [Vec3::ZERO, Vec3::new(100.0, -50.0, 7.0)] {
            for radius in [1.5, 4.0] {
                for place in [0, 9, 20, PLACES - 1] {
                    let d = place_direction(centre, radius, place);
                    let expected = on_bearing(place as f32 * STEP + STEP / 2.0);
                    assert!((d - expected).length() < 1e-4, "{centre:?} {radius} {place}: {d:?}");
                    assert!((d.length() - 1.0).abs() < 1e-5);
                }
            }
        }
    }

    /// `Vector3::Normalized` (0x007CB6E2): the direction is unit, not the chord middle's own length, radius times cos 4.5.
    #[test]
    fn place_direction_is_unit_not_the_middles_length() {
        let radius = 5.0;
        let middle = place_middle(Vec3::ZERO, radius, 3);
        assert!((middle.length() - radius * 4.5_f32.to_radians().cos()).abs() < 1e-4);
        let d = place_direction(Vec3::ZERO, radius, 3);
        assert!((d.length() - 1.0).abs() < 1e-6, "{d:?}");
        assert!((d - middle.xy() * (1.0 / middle.length())).length() < 1e-6);
    }

    /// 0x007CB6D9: the middle keeps the centre's z, so the difference is level and the direction is horizontal: a ring 50
    /// above the ground gives the very direction a ring on it does, unit in x and y alone.
    #[test]
    fn place_direction_is_level_for_a_raised_ring() {
        for place in [0, 7, 21] {
            let ground = place_direction(Vec3::ZERO, 2.0, place);
            let raised = place_direction(Vec3::new(0.0, 0.0, 50.0), 2.0, place);
            assert_eq!(ground.x.to_bits(), raised.x.to_bits(), "place {place}");
            assert_eq!(ground.y.to_bits(), raised.y.to_bits(), "place {place}");
            assert!((raised.length() - 1.0).abs() < 1e-6);
        }
    }

    /// The last place's direction comes from the middle of vertex 39 and vertex 0 (`PlaceMiddle` 0x007CB620): bearing 355.5,
    /// just west of +Y.
    #[test]
    fn place_direction_of_the_last_place_is_bearing_355_5() {
        let d = place_direction(Vec3::new(3.0, -4.0, 1.0), 2.0, PLACES - 1);
        assert!((d - on_bearing(355.5)).length() < 1e-5, "{d:?}");
        assert!(d.x < 0.0 && d.y > 0.99);
    }

    /// `PlaceFacesAway` (0x007CB700, `FCOMP` 0x007CB762 and `JP` 0x007CB76D): a place faces away from a point when its middle's
    /// direction and the direction to the point make a negative dot product, more than 90 degrees apart. A point on the bearing
    /// of place 0's middle (4.5): places 9 and 31, 81 degrees off, face it; places 11 and 29, 99 degrees off, and place 20
    /// opposite face away.
    #[test]
    fn place_faces_away_when_its_middle_is_over_90_degrees_from_the_point() {
        let centre = Vec3::new(3.0, -4.0, 1.0);
        let point = centre + (on_bearing(4.5) * 3.0).extend(0.0);
        for place in [0, 1, 9, 31, PLACES - 1] {
            assert!(!place_faces_away(centre, 2.0, place, point), "place {place}");
        }
        for place in [11, 20, 29] {
            assert!(place_faces_away(centre, 2.0, place, point), "place {place}");
        }
    }

    /// 0x007CB76D: a dot product of exactly 0 sets C3 alone, the parity is even and the jump goes to the false return: a point
    /// square to a place's middle direction is not faced away from. The point is twice the direction turned a quarter, which
    /// `Vector3::Normalized` takes back to the turned direction exactly when its squared length rounds to 4. The ring is about
    /// the origin, so the point less the centre (0x007CB72D) is the offset to the bit.
    #[test]
    fn place_faces_away_is_false_at_a_dot_product_of_zero() {
        let centre = Vec3::ZERO;
        let mut found = 0;
        for place in 0..PLACES {
            let d = place_direction(centre, 2.0, place);
            let turned = Vec3::new(-d.y, d.x, 0.0);
            let offset = turned * 2.0;
            if offset.normalized() != turned {
                continue;
            }
            let exact = f64::from(d.x) * f64::from(turned.x) + f64::from(d.y) * f64::from(turned.y);
            assert_eq!(exact, 0.0);
            assert!(!place_faces_away(centre, 2.0, place, centre + offset), "place {place}");
            found += 1;
        }
        assert!(found > 0);
    }

    /// `Vector3::Normalized` (0x00451A30, CALL 0x007CB736): a point whose squared distance from the centre is at most
    /// `NO_DIRECTION_SQUARED` lies along +x, wherever it really is. A point just west of the centre: the places of bearings
    /// 4.5 to 175.5 (0 to 19, east of the ring) face it and 20 to 39 face away, the reverse of what its own bearing gives.
    #[test]
    fn place_faces_away_takes_a_point_on_the_centre_as_plus_x() {
        let centre = Vec3::new(3.0, -4.0, 1.0);
        let offset = Vec3::new(-0.0005, 0.0003, 0.0);
        assert!(offset.length_squared() <= crate::math::NO_DIRECTION_SQUARED);
        let point = centre + offset;
        for place in 0..PLACES {
            assert_eq!(
                place_faces_away(centre, 2.0, place, point),
                place >= PLACES / 2,
                "place {place}"
            );
        }
        // Just over the bound the point's own direction counts: west, so place 30 (274.5) faces it and place 10 faces away.
        let far = centre + Vec3::new(-0.01, 0.0, 0.0);
        assert!(!place_faces_away(centre, 2.0, 30, far) && place_faces_away(centre, 2.0, 10, far));
    }

    /// 0x007CB72D then both vectors made unit: only the point's bearing from the centre counts. The same bearing (50 degrees)
    /// gives the same 40 answers for any centre, ring radius and distance of the point.
    #[test]
    fn place_faces_away_depends_on_the_bearing_alone() {
        let answers = |centre: Vec3, radius: f32, distance: f32| -> Vec<bool> {
            let point = centre + (on_bearing(50.0) * distance).extend(0.0);
            (0..PLACES)
                .map(|p| place_faces_away(centre, radius, p, point))
                .collect()
        };
        let reference = answers(Vec3::ZERO, 2.0, 1.0);
        assert_eq!(reference.iter().filter(|&&a| a).count(), PLACES / 2);
        for centre in [Vec3::ZERO, Vec3::new(100.0, -50.0, 7.0)] {
            for radius in [1.5, 4.0] {
                for distance in [0.5, 2.0, 30.0] {
                    assert_eq!(
                        answers(centre, radius, distance),
                        reference,
                        "{centre:?} {radius} {distance}"
                    );
                }
            }
        }
    }

    /// 0x007CB76D: an unordered compare sets C0 and C2, the parity is even and the jump goes to the false return: a NaN point
    /// faces no place away.
    #[test]
    fn place_faces_away_is_false_for_a_nan_point() {
        let centre = Vec3::new(3.0, -4.0, 1.0);
        let point = Vec3::new(f32::NAN, 0.0, 1.0);
        for place in 0..PLACES {
            assert!(!place_faces_away(centre, 2.0, place, point), "place {place}");
        }
    }

    /// `RefreshMeleeRing`'s slope pass (0x006AC7C7..0x006AC8BD) reads the cell height at the place's middle (0x007CB620, in the
    /// world): ground 100 above a ring about (5, 5, 0) only at place 10's middle makes place 10 near-only and no other.
    #[test]
    fn place_middle_is_where_the_slope_pass_reads_the_ground() {
        let centre = Vec3::new(5.0, 5.0, 0.0);
        let radius = ring_radius(0.5);
        let middle10 = Vec2::new(5.0, 5.0) + on_bearing(94.5) * (radius * 4.5_f32.to_radians().cos());
        let height = move |at: Vec2| if (at - middle10).length() < 1e-3 { 100.0 } else { 0.0 };
        let walls = RingWalls {
            ring_clear: &|_, _| true,
            wedge_clear: &|_| true,
            cell_height: &height,
        };
        let g = Geom {
            centre,
            radius,
            data: arc(0.0, 0.0),
        };
        let mut ring = Ring::default();
        mark_near(&mut ring, &g, 0.0, &walls);
        assert_eq!((0..PLACES).filter(|&p| ring.near[p]).collect::<Vec<_>>(), [10]);
    }

    /// A world with `target`'s own ring as `ring`, for `MeleeRings::ClearBody` (0x007CBC50) to take a body off.
    fn with_ring(target: u32, ring: Ring) -> World {
        let mut world = World::default();
        world.melee.by_target.insert(target, vec![ring]);
        world
    }

    /// `MeleeRing::ClearBodyMargin` 0x007CB200 (0x007CB214..0x007CB23A), from `ClearBody` 0x007CBBF0: every place whose guard
    /// mark (+0x14) is the id goes back to nobody, not only the first, the last place included.
    #[test]
    fn clear_body_margin_frees_every_guard_mark_of_the_id() {
        let (target, who) = (1, 7);
        let mut ring = Ring::default();
        for p in [0, 2, 3, 20, PLACES - 1] {
            ring.guard[p] = who;
        }
        let mut world = with_ring(target, ring);
        clear_body(&mut world, target, who);
        assert!(held_by(&world, target, who, |r| r.guard).is_empty());
        assert_eq!(held_by(&world, target, OBJECT_INVALID, |r| r.guard).len(), PLACES);
    }

    /// 0x007CB217: a guard mark another body holds is not the id's and stays, as does a place guarded by nobody.
    #[test]
    fn clear_body_margin_leaves_another_bodys_guard_marks() {
        let (target, who, other) = (1, 7, 8);
        let mut ring = Ring::default();
        for p in [4, 5, 9, 10] {
            ring.guard[p] = who;
        }
        for p in [6, 7, 11, 12] {
            ring.guard[p] = other;
        }
        let mut world = with_ring(target, ring);
        clear_body(&mut world, target, who);
        assert!(held_by(&world, target, who, |r| r.guard).is_empty());
        assert_eq!(held_by(&world, target, other, |r| r.guard), [6, 7, 11, 12]);
        assert_eq!(held_by(&world, target, OBJECT_INVALID, |r| r.guard).len(), PLACES - 4);
    }

    /// 0x007CB22D is the only store, to +0x14: the id's claim (+0x18) and margin (+0x1C) are not its to clear and stay through
    /// `ClearBody` (0x007CBBF0); the body marks (+0xC, +0x10) go by `ClearBody`'s own pass (0x007CBC19), the guard by this one.
    #[test]
    fn clear_body_margin_leaves_the_ids_claim_and_margin() {
        let (target, who) = (1, 7);
        let mut ring = Ring::default();
        ring.claim[1] = who;
        ring.margin[3] = who;
        ring.guard[5] = who;
        ring.body[8] = who;
        ring.body_distance[8] = 1.5;
        let mut world = with_ring(target, ring);
        clear_body(&mut world, target, who);
        assert_eq!(held_by(&world, target, who, |r| r.claim), [1]);
        assert_eq!(held_by(&world, target, who, |r| r.margin), [3]);
        assert!(held_by(&world, target, who, |r| r.guard).is_empty());
        assert!(held_by(&world, target, who, |r| r.body).is_empty());
        let ring = &world.melee.by_target.get(&target).unwrap()[0];
        assert_eq!(ring.body_distance[8], NO_BODY);
    }

    /// `MeleeRing::ClearBody` (0x007CBBF0, 0x007CBC16 to 0x007CBC41): every place whose body is the id goes back to -1, the
    /// first and the last place included, not only the first found.
    #[test]
    fn clear_body_frees_every_place_the_body_stands_on() {
        let (target, who) = (1, 7);
        let mut ring = Ring::default();
        for p in [0, 1, 2, 19, PLACES - 1] {
            ring.body[p] = who;
            ring.body_distance[p] = 1.5;
        }
        let mut world = with_ring(target, ring);
        clear_body(&mut world, target, who);
        assert!(held_by(&world, target, who, |r| r.body).is_empty());
        assert_eq!(held_by(&world, target, OBJECT_INVALID, |r| r.body).len(), PLACES);
    }

    /// 0x007CBC2F: each place cleared takes the body distance `NO_BODY` (65505.0, 0x00B07ECC), the same a fresh place has.
    #[test]
    fn clear_body_puts_the_no_body_distance_back() {
        let (target, who) = (1, 7);
        let mut ring = Ring::default();
        for p in [3, 4, PLACES - 1] {
            ring.body[p] = who;
            ring.body_distance[p] = 0.75;
        }
        let mut world = with_ring(target, ring);
        clear_body(&mut world, target, who);
        let ring = &world.melee.by_target.get(&target).unwrap()[0];
        assert_eq!(NO_BODY.to_bits(), 0x477F_E100);
        for p in [3, 4, PLACES - 1] {
            assert_eq!(ring.body_distance[p].to_bits(), NO_BODY.to_bits(), "place {p}");
        }
        assert_eq!(ring.body_distance, Ring::default().body_distance);
    }

    /// 0x007CBC19 `JNZ`: a place another body stands on keeps that body and its distance, and an empty place stays as it was.
    #[test]
    fn clear_body_leaves_another_bodys_places() {
        let (target, who, other) = (1, 7, 8);
        let mut ring = Ring::default();
        for p in [5, 6] {
            ring.body[p] = who;
            ring.body_distance[p] = 1.5;
        }
        for p in [7, 8] {
            ring.body[p] = other;
            ring.body_distance[p] = 1.25;
        }
        let mut world = with_ring(target, ring);
        clear_body(&mut world, target, who);
        assert_eq!(held_by(&world, target, other, |r| r.body), [7, 8]);
        let ring = &world.melee.by_target.get(&target).unwrap()[0];
        assert_eq!((ring.body_distance[7], ring.body_distance[8]), (1.25, 1.25));
        assert_eq!((ring.body_distance[5], ring.body_distance[6]), (NO_BODY, NO_BODY));
        assert_eq!(held_by(&world, target, OBJECT_INVALID, |r| r.body).len(), PLACES - 2);
    }

    /// `MeleeRings::ClearBody` (0x007CBC50, 0x007CBC64 to 0x007CBC97): the id comes off every ring of the owner, the last
    /// included, bodies and guard marks both.
    #[test]
    fn melee_rings_clear_body_clears_every_ring_of_the_owner() {
        let (target, who) = (1, 7);
        let rings: Vec<Ring> = (0..3)
            .map(|i| {
                let mut ring = Ring::default();
                ring.body[i] = who;
                ring.body_distance[i] = 1.5;
                ring.guard[10 + i] = who;
                ring
            })
            .collect();
        let mut world = World::default();
        world.melee.by_target.insert(target, rings);
        clear_body(&mut world, target, who);
        for (i, ring) in world.melee.by_target.get(&target).unwrap().iter().enumerate() {
            assert!(!ring.body.contains(&who), "ring {i}");
            assert!(!ring.guard.contains(&who), "ring {i}");
            assert_eq!(ring.body_distance, Ring::default().body_distance, "ring {i}");
        }
    }

    /// 0x007CBC52: the loop is over the owner's own container; another creature's rings keep the id's bodies and guards.
    #[test]
    fn melee_rings_clear_body_leaves_another_owners_rings() {
        let (owner, other_owner, who) = (1, 2, 7);
        let mut ring = Ring::default();
        ring.body[4] = who;
        ring.body_distance[4] = 1.5;
        ring.guard[6] = who;
        let mut world = with_ring(owner, ring.clone());
        world.melee.by_target.insert(other_owner, vec![ring]);
        clear_body(&mut world, owner, who);
        assert!(held_by(&world, owner, who, |r| r.body).is_empty());
        assert_eq!(held_by(&world, other_owner, who, |r| r.body), [4]);
        assert_eq!(held_by(&world, other_owner, who, |r| r.guard), [6]);
        assert_eq!(
            world.melee.by_target.get(&other_owner).unwrap()[0].body_distance[4],
            1.5
        );
    }

    /// 0x007CBC5D: an owner with no rings is left as it is; nothing is made for it and no other ring is touched.
    #[test]
    fn melee_rings_clear_body_on_an_owner_with_no_rings_does_nothing() {
        let (owner, other_owner, who) = (1, 2, 7);
        let mut ring = Ring::default();
        ring.body[4] = who;
        let mut world = with_ring(other_owner, ring);
        clear_body(&mut world, owner, who);
        assert!(!world.melee.by_target.contains_key(&owner));
        assert_eq!(held_by(&world, other_owner, who, |r| r.body), [4]);
    }

    /// `MeleeRing::ClearNearOnly` 0x007CB1A0 reads no disabled byte (0x007CB1A7..0x007CB1B9): a place the arc closes loses its
    /// mark too, where the wall pass would have let it keep it. [`Tables`]' row 2 closes places 8 to 32 facing +Y and 28 to
    /// 12 facing -Y; marked under both facings, the clear ring then takes every mark off, those inside the arc included.
    #[test]
    fn clear_near_only_clears_the_disabled_places_too() {
        let closed_south = |p: usize| p >= 28 || p <= 12;
        let mut world = World::default();
        let target = creature(&mut world, Vec3::ZERO);
        world.get_mut(target).unwrap().appearance = 2;
        world.get_mut(target).unwrap().orientation = Vec3::Y;
        let a = creature(&mut world, Vec3::new(0.0, 8.0, 0.0));
        {
            let mut f = Functions::new(&mut world);
            f.data = Some(&Tables);
            melee_ring_spot(&mut f, a, target, true, &|_, _| Some(0.0)).expect("a place on the open north side");
        }
        let no_wedge = |_: [Vec2; 3]| false;
        let mut refresh = |orientation: Vec3, clear: bool| {
            world.get_mut(target).unwrap().orientation = orientation;
            let ring_clear = move |_: Vec2, _: f32| clear;
            let walls = RingWalls {
                ring_clear: &ring_clear,
                wedge_clear: &no_wedge,
                cell_height: &|_| 0.0,
            };
            let mut f = Functions::new(&mut world);
            f.data = Some(&Tables);
            refresh_melee_ring(&mut f, target, Walls::Given(&walls));
            near_marks(&world, target)
        };
        let closed_north = |p: usize| (8..=32).contains(&p);
        refresh(Vec3::Y, false);
        let marked = refresh(Vec3::new(0.0, -1.0, 0.0), false);
        // Open facing +Y, closed facing -Y: marked by the first pass, kept through the second.
        let kept: Vec<usize> = (0..PLACES).filter(|&p| !closed_north(p) && closed_south(p)).collect();
        assert!(!kept.is_empty() && kept.iter().all(|&p| marked[p]), "{marked:?}");
        let cleared = refresh(Vec3::new(0.0, -1.0, 0.0), true);
        for (p, near) in cleared.iter().enumerate() {
            assert!(!near, "place {p} (closed {})", closed_south(p));
        }
    }

    /// 0x007CB1B2 is the only store, to +9: a claim and its margin are as they were after the clear ring's refresh takes every
    /// near-only mark off. (The refresh rebuilds the perceived bodies' marks itself after the near-only marks, their runs
    /// stopping at near-only places, 0x007CC730, so the bodies are no measure of the clear; the ring here has none.)
    #[test]
    fn clear_near_only_leaves_the_holders() {
        let mut world = World::default();
        let target = claimed_target(&mut world);
        let mut refresh = |clear: bool| {
            let ring_clear = move |_: Vec2, _: f32| clear;
            let no_wedge = |_: [Vec2; 3]| false;
            let walls = RingWalls {
                ring_clear: &ring_clear,
                wedge_clear: &no_wedge,
                cell_height: &|_| 0.0,
            };
            refresh_melee_ring(&mut Functions::new(&mut world), target, Walls::Given(&walls));
            let r = &world.melee.by_target[&target][0];
            (r.near, r.claim, r.margin)
        };
        let (near, claim, margin) = refresh(false);
        assert!(near.iter().all(|n| *n));
        assert!(claim.iter().any(|h| *h != OBJECT_INVALID) && margin.iter().any(|h| *h != OBJECT_INVALID));
        let (near, claim_after, margin_after) = refresh(true);
        assert!(near.iter().all(|n| !*n));
        assert_eq!((claim_after, margin_after), (claim, margin));
    }

    /// 0x006AC7DC..0x006AC8B2: a place's middle (halfway between its two vertices, so the radius times cos 4.5 degrees from
    /// the centre) at its cell's height is near-only when it is more than 60 degrees above or below the centre (0x006AC885
    /// FABS, 0x006AC892 against 60.0), and stays open under that.
    #[test]
    fn refresh_melee_ring_0x006ac510_the_slope_pass_marks_a_place_over_60_degrees_up_or_down() {
        let mut world = World::default();
        let target = claimed_target(&mut world);
        let radius = ring_geoms(&Functions::new(&mut world), target)[0].radius;
        let flat = radius * (STEP / 2.0).to_radians().cos();
        let height_at = |degrees: f32| flat * degrees.to_radians().tan();
        let mut refresh = |height: f32| {
            let cell_height = move |_: Vec2| height;
            let walls = RingWalls {
                cell_height: &cell_height,
                ..RingWalls::open()
            };
            refresh_melee_ring(&mut Functions::new(&mut world), target, Walls::Given(&walls));
            near_marks(&world, target)
        };
        for side in [1.0, -1.0] {
            let over = refresh(side * height_at(SLOPE_DEGREES + 5.0));
            assert!(over.iter().all(|n| *n), "{side}: {over:?}");
            let under = refresh(side * height_at(SLOPE_DEGREES - 5.0));
            assert!(under.iter().all(|n| !*n), "{side}: {under:?}");
        }
    }

    /// 0x006AC5BF, CALL 0x006AC5DC, then 0x006AC69A: the disabled arc is laid from the orientation vector's angle against
    /// +Y, and a disabled place is passed over by the wall pass, keeping the mark it had. [`Tables`]' row 2 closes 75 to -67,
    /// a span of 218 degrees: 25 places from place 8 (75 / 9) facing +Y, from place 28 (255 / 9) facing -Y.
    #[test]
    fn refresh_melee_ring_0x006ac510_a_disabled_place_keeps_its_mark_and_the_arc_turns_with_the_facing() {
        let closed_north = |p: usize| (8..=32).contains(&p);
        let closed_south = |p: usize| p >= 28 || p <= 12;
        let mut world = World::default();
        let target = creature(&mut world, Vec3::ZERO);
        world.get_mut(target).unwrap().appearance = 2;
        world.get_mut(target).unwrap().orientation = Vec3::Y;
        let a = creature(&mut world, Vec3::new(0.0, 8.0, 0.0));
        {
            let mut f = Functions::new(&mut world);
            f.data = Some(&Tables);
            melee_ring_spot(&mut f, a, target, true, &|_, _| Some(0.0)).expect("a place on the open north side");
        }
        let mut refresh = |orientation: Vec3, wedges_clear: bool| {
            world.get_mut(target).unwrap().orientation = orientation;
            let ring_clear = |_: Vec2, _: f32| false;
            let wedge_clear = move |_: [Vec2; 3]| wedges_clear;
            let walls = RingWalls {
                ring_clear: &ring_clear,
                wedge_clear: &wedge_clear,
                cell_height: &|_| 0.0,
            };
            let mut f = Functions::new(&mut world);
            f.data = Some(&Tables);
            refresh_melee_ring(&mut f, target, Walls::Given(&walls));
            near_marks(&world, target)
        };
        let south = Vec3::new(0.0, -1.0, 0.0);
        // Facing +Y with a wall in every wedge: exactly the places the arc leaves open are marked.
        let first = refresh(Vec3::Y, false);
        for (p, near) in first.iter().enumerate() {
            assert_eq!(*near, !closed_north(p), "place {p}");
        }
        // Turned to -Y: the places now open are marked too, and the ones now disabled keep what they had.
        let turned = refresh(south, false);
        for (p, near) in turned.iter().enumerate() {
            assert_eq!(*near, !closed_north(p) || !closed_south(p), "place {p}");
        }
        // Back to +Y with every wedge clear: the open places lose their marks, the disabled ones keep theirs.
        let back = refresh(Vec3::Y, true);
        for (p, near) in back.iter().enumerate() {
            assert_eq!(*near, !closed_south(p), "place {p}");
        }
    }

    /// The disabled arc is clockwise from the facing, as the places are: the broodmother's (75 to -67) closes
    /// the bearings from 75 degrees right of her nose round her back to 67 left, at any facing.
    #[test]
    fn the_arc_turns_with_the_facing() {
        let tables = Tables;
        for facing in [0.0_f32, 90.0, 200.0] {
            let mut world = World::default();
            let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
            world.get_mut(target).unwrap().appearance = 2;
            world.get_mut(target).unwrap().set_facing(facing);
            let closed_from = bearing(-facing.to_radians().sin(), facing.to_radians().cos()) + 75.0;
            // Attackers from every side: none stands in the closed arc.
            for k in 0..8 {
                let (s, c) = (k as f32 * 45.0).to_radians().sin_cos();
                let a = creature(&mut world, Vec3::new(8.0 * s, 8.0 * c, 0.0));
                let mut f = Functions::new(&mut world);
                f.data = Some(&tables);
                if let Some(got) = melee_ring_spot(&mut f, a, target, true, &|_, _| Some(0.0)) {
                    let into = (bearing_of(got, Vec2::new(0.0, 0.0)) - closed_from).rem_euclid(360.0);
                    assert!(
                        into > 218.0,
                        "facing {facing}: bearing {} into the arc by {into}",
                        bearing_of(got, Vec2::new(0.0, 0.0))
                    );
                }
            }
        }
    }

    /// A body standing on the ring's centre faces (1, 0) (`Vector3::Normalized` 0x00451A30 of a vector within a millimetre:
    /// `PlaceOfPoint` 0x007CAF60 and `PlaceFacesAway` 0x007CB700 both take it): its run starts on the place under 90 degrees and
    /// each way stops at the first place whose middle faces away from +x, so it covers the east half only, listed as the walk
    /// pushes them (`PlacesCoveredBy` 0x007CC730): the bearing's place, the up run, then the down run. `PointInTriangle`
    /// (0x004EB070) holds the edges as inside and one winding only.
    #[test]
    fn places_covered_by_0x007cc730_a_body_on_the_centre_faces_plus_x() {
        /// Fixture: the ring's radius.
        const RADIUS: f32 = 1.65;
        /// Fixture: the body's personal space.
        const WIDTH: f32 = 0.35;
        /// Fixture: the place under 90 degrees (of 40, 9 degrees each), where a body facing +x starts its run.
        const EAST: usize = 10;
        /// Fixture: the last place facing +x on the up run (the middle of 171 degrees).
        const UP_END: usize = 19;
        let run = body_places(
            Vec2::new(0.0, 0.0),
            RADIUS,
            Vec2::new(0.0, 0.0),
            WIDTH,
            &[false; PLACES],
        );
        let expected: Vec<usize> = std::iter::once(EAST)
            .chain(EAST + 1..=UP_END)
            .chain((0..EAST).rev())
            .collect();
        assert_eq!(run, expected);
        // Off the centre, the walk's order is the same: the bearing's place first, then up, then down.
        /// Fixture: a body just outside the ring at a bearing of about 4.5 degrees, the middle of place 0, so it covers place 0
        /// and its neighbours 1 and 39 alone.
        const MID_PLACE_0: Vec2 = Vec2::new(0.15, 1.9);
        let off = body_places(Vec2::new(0.0, 0.0), RADIUS, MID_PLACE_0, WIDTH, &[false; PLACES]);
        assert_eq!(off, [0, 1, PLACES - 1]);
        let (p, a, b) = (Vec2::new(0.0, 0.5), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0));
        // Centre, vertex, next vertex clockwise from +Y: inside, edges included; the other winding holds nothing.
        let c = Vec2::new(0.2, 0.9);
        assert!(point_in_triangle(Vec2::new(0.05, 0.5), a, b, c) && point_in_triangle(p, a, b, c));
        assert!(
            !point_in_triangle(Vec2::new(0.05, 0.5), a, c, b) && !point_in_triangle(Vec2::new(-0.05, 0.5), a, b, c)
        );
    }

    /// Fixture: the ring radius of the `PlacesCoveredBy` tests.
    const COVER_RADIUS: f32 = 1.65;
    /// Fixture: a body's personal space in the `PlacesCoveredBy` tests.
    const COVER_WIDTH: f32 = 0.35;
    /// Fixture: a body just outside the ring at about 4.5 degrees, the middle of place 0: of width [`COVER_WIDTH`] it covers
    /// places 0, 1 and 39 alone.
    const COVER_MID_0: Vec2 = Vec2::new(0.15, 1.9);
    /// Fixture: its mirror at about 355.5 degrees, the middle of place 39.
    const COVER_MID_39: Vec2 = Vec2::new(-0.15, 1.9);

    /// `body_places` about the origin on a ring of [`COVER_RADIUS`].
    fn covered(at: Vec2, width: f32, near: &[bool; PLACES]) -> Vec<usize> {
        body_places(Vec2::new(0.0, 0.0), COVER_RADIUS, at, width, near)
    }

    /// 0x007CC74A..0x007CC754: `WithinRadius2D` (0x004EB340) of the point and width against the centre and the stored radius,
    /// the bound included. A body of 0.5 on a ring of 1.5 counts at exactly 2 m and lists nothing at 2.01 m.
    #[test]
    fn places_covered_by_0x007cc730_lists_nothing_beyond_the_radius_and_width() {
        let at = |y: f32| body_places(Vec2::new(0.0, 0.0), 1.5, Vec2::new(0.0, y), 0.5, &[false; PLACES]);
        assert_eq!(at(2.0).first(), Some(&0));
        assert!(at(2.01).is_empty());
        let east = body_places(Vec2::new(3.0, -1.0), 1.5, Vec2::new(5.01, -1.0), 0.5, &[false; PLACES]);
        assert!(east.is_empty(), "the bound about the ring's own centre: {east:?}");
    }

    /// 0x007CC75F..0x007CC773: the place under the bearing is pushed before any test, so it is listed even when near-only;
    /// with every place near-only it is the whole list.
    #[test]
    fn places_covered_by_0x007cc730_lists_the_bearings_place_whatever_it_is() {
        assert_eq!(covered(COVER_MID_0, COVER_WIDTH, &[true; PLACES]), [0]);
        assert_eq!(covered(COVER_MID_39, COVER_WIDTH, &[true; PLACES]), [PLACES - 1]);
    }

    /// 0x007CC782..0x007CC788: the up walk takes index + k through `WrapPlaceIndex` (0x007CAFF0): from place 39 it goes on to
    /// place 0, listed right after the bearing's place, before the down run's 38.
    #[test]
    fn places_covered_by_0x007cc730_the_up_walk_wraps_past_the_last_place() {
        assert_eq!(
            covered(COVER_MID_39, COVER_WIDTH, &[false; PLACES]),
            [PLACES - 1, 0, PLACES - 2]
        );
    }

    /// 0x007CC7A5, 0x007CC818: a near-only place ends that way's walk unlisted, though the body covers it, and the places past
    /// it go unlisted too: a wide body that covers places 2 and 38 lists neither beyond a near-only 1 and 39.
    #[test]
    fn places_covered_by_0x007cc730_a_near_only_place_stops_the_walk() {
        let mut up = [false; PLACES];
        up[1] = true;
        assert_eq!(covered(COVER_MID_0, COVER_WIDTH, &up), [0, PLACES - 1]);
        let mut down = [false; PLACES];
        down[PLACES - 1] = true;
        assert_eq!(covered(COVER_MID_0, COVER_WIDTH, &down), [0, 1]);
        let wide = covered(COVER_MID_0, 1.0, &[false; PLACES]);
        assert!(wide.contains(&2) && wide.contains(&(PLACES - 2)), "{wide:?}");
        let mut both = [false; PLACES];
        both[1] = true;
        both[PLACES - 1] = true;
        assert_eq!(covered(COVER_MID_0, 1.0, &both), [0]);
    }

    /// 0x007CC7B3, 0x007CC826: `PlaceFacesAway` (0x007CB700) stops each way. A body on the centre is inside every place's
    /// triangle (the centre is a vertex of each), so every place is covered; it faces +x, and the walks stop at the first
    /// place whose middle faces away: places 20 to 39, the west half, are not listed.
    #[test]
    fn places_covered_by_0x007cc730_a_place_facing_away_stops_the_walk() {
        let run = covered(Vec2::new(0.0, 0.0), COVER_WIDTH, &[false; PLACES]);
        assert_eq!(run.len(), PLACES / 2, "{run:?}");
        assert!(run.iter().all(|&p| p < PLACES / 2), "{run:?}");
        for p in 0..PLACES {
            assert!(
                place_covered_by_circle(Vec2::new(0.0, 0.0), COVER_RADIUS, p, Vec2::new(0.0, 0.0), COVER_WIDTH),
                "place {p} is covered"
            );
        }
    }

    /// 0x007CC7CC, 0x007CC83F: `PlaceCoveredByCircle` (0x007CB790) of the body's width stops each way at the first place its
    /// circle misses: a body of [`COVER_WIDTH`] lists 0, 1 and 39, one of 1.0 m spreads further both ways, each way a run of
    /// neighbours.
    #[test]
    fn places_covered_by_0x007cc730_the_bodys_width_sets_how_far_each_way_runs() {
        assert_eq!(covered(COVER_MID_0, COVER_WIDTH, &[false; PLACES]), [0, 1, PLACES - 1]);
        let wide = covered(COVER_MID_0, 1.0, &[false; PLACES]);
        assert!(wide.len() > 3, "{wide:?}");
        let up = wide.iter().skip(1).take_while(|&&p| p < PLACES / 2).count();
        assert!(wide[1..=up].iter().copied().eq(1..=up), "{wide:?}");
        assert!(
            wide[up + 1..]
                .iter()
                .copied()
                .eq((PLACES - (wide.len() - 1 - up)..PLACES).rev()),
            "{wide:?}"
        );
    }

    /// 0x007CC7EB: the down walk runs whatever ended the up one, and its places follow the up run's: from place 0 the list is
    /// 0, then 1, then 39 (`WrapPlaceIndex` of -1); with the up walk stopped at once by a near-only place 1 the down walk
    /// still lists 39.
    #[test]
    fn places_covered_by_0x007cc730_the_down_walk_follows_the_up_walk() {
        assert_eq!(covered(COVER_MID_0, COVER_WIDTH, &[false; PLACES]), [0, 1, PLACES - 1]);
        let mut near = [false; PLACES];
        near[1] = true;
        assert_eq!(covered(COVER_MID_0, COVER_WIDTH, &near), [0, PLACES - 1]);
    }

    /// 0x007CC7E6, 0x007CC85C: each way runs on its own, at most 39 steps; `PlaceFacesAway` (0x007CB700) ends them within a
    /// quarter turn of the bearing either side, so they never meet: for a body at every bearing, wide or on the ring, no place
    /// is listed twice and the list is under the ring's count.
    #[test]
    fn places_covered_by_0x007cc730_each_way_stops_short_of_the_other() {
        for k in 0..PLACES {
            let (s, c) = (k as f32 * STEP + 1.0).to_radians().sin_cos();
            for (distance, width) in [(COVER_RADIUS, 1.0), (1.9, COVER_WIDTH), (0.5, 2.0)] {
                let run = covered(Vec2::new(s, c) * distance, width, &[false; PLACES]);
                let mut seen = run.clone();
                seen.sort_unstable();
                seen.dedup();
                assert_eq!(seen.len(), run.len(), "bearing {k}: {run:?}");
                assert!(run.len() < PLACES, "bearing {k}: {run:?}");
            }
        }
    }

    /// A ring of stored `radius` about `centre`, open all round, of no crust node.
    fn plain_geom(centre: Vec3, radius: f32) -> Geom {
        Geom {
            centre,
            radius,
            data: RingData {
                space: 0.0,
                offset: 0.0,
                start: 0.0,
                end: 0.0,
                always: false,
                crust: 0,
            },
        }
    }

    /// The places `who` stands on as a body (+0xC), in place order.
    fn bodies_of(ring: &Ring, who: u32) -> Vec<usize> {
        (0..PLACES).filter(|&p| ring.body[p] == who).collect()
    }

    /// The places whose guard mark (+0x14) is `who`, in place order.
    fn guards_of(ring: &Ring, who: u32) -> Vec<usize> {
        (0..PLACES).filter(|&p| ring.guard[p] == who).collect()
    }

    /// Fixture: the body marked in the `MarkPerceivedBody` tests, and another.
    const WHO: u32 = 7;
    const OTHER: u32 = 8;

    /// The [`COVER_RADIUS`] ring about the origin.
    fn cover_geom() -> Geom {
        plain_geom(Vec3::ZERO, COVER_RADIUS)
    }

    /// 0x007CC8A5: `ClearBody` runs first: the body's old places (20, 21) and its guard mark (25) go before it is marked at
    /// the north again, and another body's place stays.
    #[test]
    fn mark_perceived_body_0x007cc870_clears_the_bodys_old_marks_first() {
        let mut ring = Ring::default();
        for p in [20, 21] {
            ring.body[p] = WHO;
            ring.body_distance[p] = 1.5;
        }
        ring.guard[25] = WHO;
        ring.body[30] = OTHER;
        ring.body_distance[30] = 1.5;
        ring.mark_perceived_body(&cover_geom(), WHO, COVER_MID_0.extend(0.0), COVER_WIDTH);
        assert_eq!(bodies_of(&ring, WHO), [0, 1, PLACES - 1]);
        assert!(!guards_of(&ring, WHO).contains(&25));
        assert_eq!(ring.body_distance[20], NO_BODY);
        assert_eq!(bodies_of(&ring, OTHER), [30]);
    }

    /// 0x007CCA1F: a body out of reach (5 m off a ring of 1.65 for a width of 0.35) lists no place and marks none, its guard
    /// marks too; its old marks are cleared all the same.
    #[test]
    fn mark_perceived_body_0x007cc870_a_body_covering_nothing_marks_nothing() {
        let mut ring = Ring::default();
        ring.body[3] = WHO;
        ring.body_distance[3] = 1.5;
        ring.guard[6] = WHO;
        ring.claim[0] = OTHER;
        ring.mark_perceived_body(&cover_geom(), WHO, Vec3::new(0.0, 5.0, 0.0), COVER_WIDTH);
        assert!(bodies_of(&ring, WHO).is_empty());
        assert!(guards_of(&ring, WHO).is_empty());
        assert_eq!(ring.claim[0], OTHER, "nothing listed, nothing freed");
    }

    /// 0x007CC92D..0x007CC9C7: a body inside the stored radius, beyond a millimetre of the centre, is tested on the radius
    /// along its bearing: deep inside or on the circle, it covers the same places.
    #[test]
    fn mark_perceived_body_0x007cc870_a_body_inside_is_tested_on_the_radius() {
        let dir = Vec3::new(0.6, 0.8, 0.0);
        let places = |at: Vec3| {
            let mut ring = Ring::default();
            ring.mark_perceived_body(&cover_geom(), WHO, at, COVER_WIDTH);
            bodies_of(&ring, WHO)
        };
        let on = places(dir * COVER_RADIUS);
        assert!(!on.is_empty());
        assert_eq!(places(dir * 0.5), on);
        assert_eq!(places(dir * 0.01), on);
        // Tested where it stood, 0.5 m out with a width of 0.35, it would cover other places: the walk is given the moved
        // point.
        assert_ne!(
            body_places(
                Vec2::new(0.0, 0.0),
                COVER_RADIUS,
                (dir * 0.5).xy(),
                COVER_WIDTH,
                &[false; PLACES]
            ),
            on
        );
    }

    /// 0x007CC934, 0x007CC969: a body beyond the radius, or within a millimetre of the centre, is tested where it stands, at
    /// the ring's height (`PointAtRingHeight` 0x007CAF30: a ring centred 3 m up takes a body on the ground as level with it).
    /// On the centre it faces +x, the east half.
    #[test]
    fn mark_perceived_body_0x007cc870_a_body_outside_or_on_the_centre_stays_where_it_is() {
        let outside = Vec2::new(0.15, 2.2);
        let mut ring = Ring::default();
        ring.mark_perceived_body(&cover_geom(), WHO, outside.extend(0.0), COVER_WIDTH);
        let want = body_places(
            Vec2::new(0.0, 0.0),
            COVER_RADIUS,
            outside,
            COVER_WIDTH,
            &[false; PLACES],
        );
        let mut want_sorted = want.clone();
        want_sorted.sort_unstable();
        assert_eq!(bodies_of(&ring, WHO), want_sorted);
        let raised = plain_geom(Vec3::new(2.0, -1.0, 3.0), COVER_RADIUS);
        let mut ring = Ring::default();
        ring.mark_perceived_body(&raised, WHO, Vec3::new(2.15, 0.9, 0.0), COVER_WIDTH);
        assert_eq!(bodies_of(&ring, WHO), [0, 1, PLACES - 1]);
        let mut ring = Ring::default();
        ring.mark_perceived_body(&cover_geom(), WHO, Vec3::ZERO, COVER_WIDTH);
        assert_eq!(bodies_of(&ring, WHO), (0..PLACES / 2).collect::<Vec<_>>());
    }

    /// 0x007CCA61..0x007CCA78: an empty place (body -1) takes the body whatever distance it holds; a place whose body is
    /// farther takes it too; the distance stored is the body's own in plan (its squares summed and the root, each stored as
    /// a float), not the radius it was tested on.
    #[test]
    fn mark_perceived_body_0x007cc870_an_empty_or_farther_place_takes_the_body_at_its_own_distance() {
        let mut ring = Ring::default();
        ring.body_distance[0] = 0.5;
        ring.body[1] = OTHER;
        ring.body_distance[1] = 3.0;
        let at = Vec3::new(0.15, 1.9, 0.0);
        ring.mark_perceived_body(&cover_geom(), WHO, at, COVER_WIDTH);
        let squared = (f64::from(at.y) * f64::from(at.y) + f64::from(at.x) * f64::from(at.x)) as f32;
        let distance = f64::from(squared).sqrt() as f32;
        for p in [0, 1] {
            assert_eq!(ring.body[p], WHO, "place {p}");
            assert_eq!(ring.body_distance[p].to_bits(), distance.to_bits(), "place {p}");
        }
        let mut ring = Ring::default();
        ring.mark_perceived_body(&cover_geom(), WHO, Vec3::new(0.0, 0.5, 0.0), COVER_WIDTH);
        assert_eq!(ring.body_distance[0], 0.5);
    }

    /// 0x007CCA6D: the compare is strict: a place whose body is as near keeps it (the body marked first wins), as does one
    /// whose body is nearer.
    #[test]
    fn mark_perceived_body_0x007cc870_a_body_as_near_or_nearer_keeps_its_place() {
        let at = COVER_MID_0.extend(0.0);
        let distance = at.distance(Vec3::ZERO);
        let mut ring = Ring::default();
        ring.body[0] = OTHER;
        ring.body_distance[0] = distance;
        ring.body[1] = OTHER;
        ring.body_distance[1] = 1.0;
        ring.mark_perceived_body(&cover_geom(), WHO, at, COVER_WIDTH);
        assert_eq!((ring.body[0], ring.body_distance[0]), (OTHER, distance));
        assert_eq!((ring.body[1], ring.body_distance[1]), (OTHER, 1.0));
        assert_eq!(bodies_of(&ring, WHO), [PLACES - 1]);
    }

    /// 0x007CCA80..0x007CCA86: every listed place loses its claim, margin and guard marks, a place a nearer body keeps
    /// included; a place not listed keeps its marks.
    #[test]
    fn mark_perceived_body_0x007cc870_every_listed_place_loses_its_claim_margin_and_guard() {
        let mut ring = Ring::default();
        ring.body[0] = OTHER;
        ring.body_distance[0] = 1.0;
        for p in [0, 1, 10] {
            ring.claim[p] = 3;
            ring.margin[p] = 4;
            ring.guard[p] = 5;
        }
        ring.mark_perceived_body(&cover_geom(), WHO, COVER_MID_0.extend(0.0), COVER_WIDTH);
        for p in [0, 1] {
            assert_eq!(
                (ring.claim[p], ring.margin[p], ring.guard[p]),
                (OBJECT_INVALID, OBJECT_INVALID, OBJECT_INVALID),
                "{p}"
            );
        }
        assert_eq!(ring.body[0], OTHER);
        assert_eq!((ring.claim[10], ring.margin[10], ring.guard[10]), (3, 4, 5));
    }

    /// 0x007CCA91..0x007CCAB3: the guard marks go `MARGIN` places outward from p - h - 1 and p + h + 1, p the place under the
    /// point, h = (n - 1) >> 1: three places listed about place 0 give h = 1, so places 38, 37 and 2, 3; a place another body
    /// guards keeps its mark (`MarkMargin` 0x007CB920 writes only a free guard).
    #[test]
    fn mark_perceived_body_0x007cc870_guards_the_places_beyond_the_run() {
        let mut ring = Ring::default();
        ring.mark_perceived_body(&cover_geom(), WHO, COVER_MID_0.extend(0.0), COVER_WIDTH);
        assert_eq!(bodies_of(&ring, WHO).len(), 3);
        assert_eq!(guards_of(&ring, WHO), [2, 3, PLACES - 3, PLACES - 2]);
        let mut ring = Ring::default();
        ring.guard[3] = OTHER;
        ring.mark_perceived_body(&cover_geom(), WHO, COVER_MID_0.extend(0.0), COVER_WIDTH);
        assert_eq!(guards_of(&ring, WHO), [2, PLACES - 3, PLACES - 2]);
        assert_eq!(ring.guard[3], OTHER);
    }

    /// 0x007CC8B5..0x007CC8F8: the distance is taken at the ring's height (`PointAtRingHeight` 0x007CAF30): a body half a
    /// metre off the centre in plan and 10 m below it is inside the radius, so it is put on the radius (the three places
    /// about its bearing, not the many a body 0.5 m out covers) and the distance stored is 0.5.
    #[test]
    fn mark_perceived_body_0x007cc870_measures_the_body_at_the_rings_height() {
        let raised = plain_geom(Vec3::new(2.0, -1.0, 10.0), COVER_RADIUS);
        let mut ring = Ring::default();
        ring.mark_perceived_body(&raised, WHO, Vec3::new(2.0, -0.5, 0.0), COVER_WIDTH);
        let mut on = Ring::default();
        on.mark_perceived_body(&raised, WHO, Vec3::new(2.0, -1.0 + COVER_RADIUS, 10.0), COVER_WIDTH);
        assert!(!bodies_of(&on, WHO).is_empty());
        assert_eq!(bodies_of(&ring, WHO), bodies_of(&on, WHO));
        assert_eq!(ring.body_distance[0], 0.5);
    }

    /// 0x007CCA91 (`LEA ECX, [ESP+0x54]`): the guard marks are centred on the place of the point as it stood. A body inside
    /// the radius at the bearing of place 0's middle covers places 39, 0 and 1 from the radius, and guards 37, 38 and 2, 3,
    /// as one standing on the circle does.
    #[test]
    fn mark_perceived_body_0x007cc870_guards_about_the_place_of_the_point_as_it_stood() {
        let mut ring = Ring::default();
        let inside = Vec2::new(COVER_MID_0.x * 0.25, COVER_MID_0.y * 0.25);
        ring.mark_perceived_body(&cover_geom(), WHO, inside.extend(0.0), COVER_WIDTH);
        assert_eq!(bodies_of(&ring, WHO), [0, 1, PLACES - 1]);
        assert_eq!(guards_of(&ring, WHO), [2, 3, PLACES - 3, PLACES - 2]);
    }

    /// `Claim` (0x007CC2B0, 0x007CC4B5 to 0x007CC4C6) hands `MarkClaimMargin` (0x007CB870) the place below its run (c - m - 1),
    /// the place above it (c + m + 1) and the attacker: the attacker's margin is the two places beyond each end of the run it
    /// claimed, and no other.
    #[test]
    fn a_claims_margin_is_the_two_places_beyond_each_end_of_its_run() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
        spot(&mut world, a, target, &|_| true).unwrap();
        let ring = &world.melee.by_target.get(&target).unwrap()[0];
        let count = PLACES as i32;
        let n = ring.claim.iter().filter(|h| **h == a).count() as i32;
        assert!(n % 2 == 1 && n + 4 <= count, "a run of {n} places");
        let m = n / 2;
        let held = |p: i32| ring.claim[p.rem_euclid(count) as usize] == a;
        let c = (0..count)
            .find(|&c| (-m..=m).all(|k| held(c + k)))
            .expect("the claimed places are one run");
        let mut beyond: Vec<usize> = [c - m - 2, c - m - 1, c + m + 1, c + m + 2]
            .iter()
            .map(|p| p.rem_euclid(count) as usize)
            .collect();
        beyond.sort_unstable();
        assert_eq!(margin_of(ring, a), beyond, "run of {n} about place {c}");
    }

    /// A body's guard marks sit two places beyond a span of its covered count, symmetric about its bearing's place, not at the
    /// ends of the run (`MarkMargin` 0x007CB920 from `p - h - 1` and `p + h + 1`, h = (n - 1) >> 1).
    #[test]
    fn a_bodys_guard_marks_sit_two_places_beyond_the_count_symmetric_about_its_bearing() {
        let mut world = World::default();
        let target = creature(&mut world, Vec3::new(0.0, 0.0, 0.0));
        let a = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
        spot(&mut world, a, target, &|_| true).unwrap();
        let body = creature(&mut world, Vec3::new(0.1, 1.8, 0.0));
        world.get_mut(target).unwrap().creature.perception.replace([body]);
        refresh_bodies(&mut Functions::new(&mut world), &RingWalls::open());
        let ring = &world.melee.by_target.get(&target).unwrap()[0];
        let n = ring.body.iter().filter(|b| **b == body).count() as i32;
        let p = place_of_point(Vec2::new(0.0, 0.0), Vec2::new(0.1, 1.8)) as i32;
        let h = (n - 1) >> 1;
        for i in 0..MARGIN {
            for at in [p - h - 1 - i, p + h + 1 + i] {
                assert_eq!(
                    ring.guard[at.rem_euclid(PLACES as i32) as usize],
                    body,
                    "place {at}, count {n}"
                );
            }
        }
    }

    /// Runs `stand_point` on a ring at the origin, radius 2, place 0, where a point fits when its distance from the centre
    /// passes `ok` (level, height 0). Answers the point and the distances tried, in order.
    fn stand_tries(near: f32, far: f32, near_ok: bool, ok: impl Fn(f32) -> bool) -> (Option<Vec3>, Vec<f32>) {
        let tried = std::cell::RefCell::new(Vec::new());
        let fits = |p: Vec2| {
            let r = p.length();
            tried.borrow_mut().push(r);
            ok(r).then_some(0.0)
        };
        let got = stand_point(Vec3::ZERO, 2.0, 0, near, far, near_ok, &fits);
        (got, tried.into_inner())
    }

    /// `MeleeRing::StandPoint` (0x007CBA90) tries the stand radius `far` first, along the place's direction, and a point that
    /// fits there is the answer, with the height `PointFits` gives it; nothing else is tried.
    #[test]
    fn stand_point_answers_the_point_at_the_stand_radius_when_it_fits() {
        let tried = std::cell::RefCell::new(0);
        let fits = |_: Vec2| {
            *tried.borrow_mut() += 1;
            Some(0.25)
        };
        let got = stand_point(Vec3::ZERO, 2.0, 0, 1.0, 3.0, true, &fits).unwrap();
        let expected = on_bearing(STEP / 2.0) * 3.0;
        assert!((got.xy() - expected).length() < 1e-5, "{got:?}");
        assert_eq!(got.z, 0.25);
        assert_eq!(*tried.borrow(), 1);
    }

    /// Without `near_ok` (param_8) a stand radius that does not fit answers nothing, and no other radius is tried
    /// (0x007CBB2A).
    #[test]
    fn stand_point_without_near_ok_tries_only_the_stand_radius() {
        let (got, tried) = stand_tries(1.0, 2.0, false, |_| false);
        assert!(got.is_none());
        assert_eq!(tried.len(), 1);
        assert!((tried[0] - 2.0).abs() < 1e-5);
    }

    /// With `near_ok` the step is `STAND_POINT_STEP_FRACTION` of far - near, and the first retry is at far - step.
    #[test]
    fn stand_point_steps_by_the_fraction_of_the_span() {
        let (_, tried) = stand_tries(1.0, 2.0, true, |_| false);
        let step = STAND_POINT_STEP_FRACTION * (2.0 - 1.0);
        assert!(step > STAND_POINT_MIN_STEP);
        assert!((tried[1] - (2.0 - step)).abs() < 1e-5, "{tried:?}");
        assert!((tried[2] - (2.0 - 2.0 * step)).abs() < 1e-5, "{tried:?}");
    }

    /// The step is at least `STAND_POINT_MIN_STEP`: with a span whose share is under it, the radii go in by the floor.
    #[test]
    fn stand_point_step_has_a_floor() {
        // The share is 0.1 * 0.045 = 0.0045, under the floor: 2.0, then 1.99, 1.98, 1.97, 1.96, and 1.95 is not over 1.955.
        let (got, tried) = stand_tries(1.955, 2.0, true, |_| false);
        assert!(got.is_none());
        assert_eq!(tried.len(), 5, "{tried:?}");
        for (i, r) in tried.iter().enumerate() {
            assert!((r - (2.0 - i as f32 * STAND_POINT_MIN_STEP)).abs() < 1e-5, "{tried:?}");
        }
    }

    /// The retries run while the radius is over `near`: the last tried is over it, and one more step would not be
    /// (0x007CBB73, 0x007CBBD6). A first retry not over `near` is not tried at all.
    #[test]
    fn stand_point_gives_up_at_the_near_radius() {
        let (got, tried) = stand_tries(1.0, 2.0, true, |_| false);
        assert!(got.is_none());
        let step = STAND_POINT_STEP_FRACTION * (2.0 - 1.0);
        let last = *tried.last().unwrap();
        assert!(last > 1.0 && last - step < 1.0 + 1e-4, "{tried:?}");
        assert!(tried.iter().all(|&r| r > 1.0 - 1e-5), "{tried:?}");
        // far - step = 1.99 is under near 1.995: only the stand radius is tried.
        let (got, tried) = stand_tries(1.995, 2.0, true, |_| false);
        assert!(got.is_none());
        assert_eq!(tried.len(), 1, "{tried:?}");
    }

    /// Radii are tried outermost first and the first that fits is the answer; none further in is tried (0x007CBBC0).
    #[test]
    fn stand_point_answers_the_outermost_radius_that_fits() {
        let (got, tried) = stand_tries(1.0, 2.0, true, |r| r < 1.85);
        let got = got.unwrap();
        assert!((got.xy().length() - 1.8).abs() < 1e-4, "{got:?}");
        assert_eq!(tried.len(), 3, "{tried:?}");
        assert!(tried.windows(2).all(|w| w[0] > w[1]), "{tried:?}");
    }

    /// With no radius fitting, the answer is nothing.
    #[test]
    fn stand_point_answers_nothing_when_no_radius_fits() {
        let (got, tried) = stand_tries(1.0, 2.0, true, |_| false);
        assert!(got.is_none());
        assert!(tried.len() > 2, "{tried:?}");
    }

    /// The point is along the place's middle (`PlaceDirection` 0x007CB6B0), from the ring's own centre, its xy only: for
    /// place 10 of a ring off the origin, the point is the centre plus `far` on bearing 94.5.
    #[test]
    fn stand_point_is_along_the_places_direction_from_the_centre() {
        let centre = Vec3::new(5.0, -3.0, 1.0);
        let got = stand_point(centre, 2.0, 10, 1.0, 3.0, false, &|_| Some(1.0)).unwrap();
        let expected = centre.xy() + on_bearing(10.0 * STEP + STEP / 2.0) * 3.0;
        assert!((got.xy() - expected).length() < 1e-4, "{got:?}");
        assert_eq!(got.z, 1.0);
    }

    /// Every point goes through `MeleeRing::PointFits` (0x007CB0E0, CALL 0x007CBB0A and 0x007CBBB9): a point the grid has
    /// clear but whose slope from the ring's centre is over 60 degrees does not fit, and the search goes on inward to the
    /// first radius on level ground; without `near_ok` the steep stand radius answers nothing.
    #[test]
    fn stand_point_passes_over_a_radius_too_steep_from_the_centre() {
        // Ground 10 up beyond 1.85 from the centre (about 79 degrees at 2.0), level inside.
        let tried = std::cell::RefCell::new(0);
        let fits = |p: Vec2| {
            *tried.borrow_mut() += 1;
            Some(if p.length() > 1.85 { 10.0 } else { 0.0 })
        };
        let got = stand_point(Vec3::ZERO, 2.0, 0, 1.0, 2.0, true, &fits).unwrap();
        assert!((got.xy().length() - 1.8).abs() < 1e-4, "{got:?}");
        assert_eq!(got.z, 0.0);
        assert_eq!(*tried.borrow(), 3);
        assert!(stand_point(Vec3::ZERO, 2.0, 0, 1.0, 2.0, false, &fits).is_none());
    }

    use crate::scripting::value::Value;

    /// `ScriptCommand::GETCREATURESINMELEERING` (0x006712F0) run by `caller` with `args`, as a script's ACTION runs it:
    /// the run's error, or what it leaves on the stack.
    fn run_in_melee_ring(
        w: &mut World,
        caller: u32,
        args: &[Value],
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        use crate::scripting::commands::names::GET_CREATURES_IN_MELEE_RING;
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: GET_CREATURES_IN_MELEE_RING,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        machine.run(&script, &mut Functions::new(w))?;
        Ok(machine.stack().to_vec())
    }

    /// The ids in the one object array the command pushed (0x006714AF).
    fn pushed_ids(got: &[Value]) -> Vec<u32> {
        match got {
            [Value::Array(_, items)] => items.to_vec().iter().map(|v| v.object().expect("an object")).collect(),
            other => panic!("one array wanted, {other:?} found"),
        }
    }

    /// An owner of `group`, facing +Y, in a test world whose rings are `rings` (each the bodies on the places given).
    fn ring_owner(w: &mut World, area: u32, group: i32, rings: &[&[(usize, u32)]]) -> u32 {
        let owner = crate::test_support::creature(w, area, group, Vec3::ZERO);
        w.get_mut(owner).unwrap().orientation = Vec3::Y;
        let built = rings
            .iter()
            .map(|bodies| {
                let mut ring = Ring::default();
                for &(place, body) in *bodies {
                    ring.body[place] = body;
                }
                ring
            })
            .collect();
        w.melee.by_target.insert(owner, built);
        owner
    }

    /// 0x00671329, 0x00671361, 0x00671375, 0x0067138F: the owner, the start, the end and the hostile flag are popped in that
    /// order; the ring is popped only for more than 4 arguments (`CMP argc,4 / JLE` at 0x006713A1), else it is ring 0
    /// (0x0067139D).
    #[test]
    fn get_creatures_in_melee_ring_0x006712f0_pops_its_arguments_in_order_the_ring_last_and_optional() {
        use Value::{Float as F, Int as I, Object as O};
        let (mut w, area) = crate::test_support::world();
        let (b0, b1, far) = (
            crate::test_support::creature(&mut w, area, 0, Vec3::ZERO),
            crate::test_support::creature(&mut w, area, 0, Vec3::ZERO),
            crate::test_support::creature(&mut w, area, 0, Vec3::ZERO),
        );
        let owner = ring_owner(&mut w, area, 0, &[&[(0, b0), (20, far)], &[(0, b1)]]);
        // Start 0 and end 9 cover place 0 alone; swapped, 9 to 0 is the rest of the ring.
        let four = run_in_melee_ring(&mut w, owner, &[O(owner), F(0.0), F(9.0), I(0)]).unwrap();
        assert_eq!(pushed_ids(&four), [b0], "four arguments: ring 0");
        let five = run_in_melee_ring(&mut w, owner, &[O(owner), F(0.0), F(9.0), I(0), I(1)]).unwrap();
        assert_eq!(pushed_ids(&five), [b1], "the fifth is the ring");
        let swapped = run_in_melee_ring(&mut w, owner, &[O(owner), F(9.0), F(0.0), I(0)]).unwrap();
        assert_eq!(pushed_ids(&swapped), [far], "the second argument is the start");
    }

    /// 0x00671332: a pop of the wrong type fails the script (-639), whichever argument it is, the ring among them where it
    /// is given.
    #[test]
    fn get_creatures_in_melee_ring_0x006712f0_a_failed_pop_fails_the_script() {
        use Value::{Float as F, Int as I, Object as O};
        let (mut w, area) = crate::test_support::world();
        let owner = ring_owner(&mut w, area, 0, &[&[]]);
        let s = || Value::String(std::sync::Arc::from("x"));
        for args in [
            vec![s(), F(0.0), F(9.0), I(0)],
            vec![O(owner), s(), F(9.0), I(0)],
            vec![O(owner), F(0.0), s(), I(0)],
            vec![O(owner), F(0.0), F(9.0), s()],
            vec![O(owner), F(0.0), F(9.0), I(0), s()],
        ] {
            assert!(run_in_melee_ring(&mut w, owner, &args).is_err(), "{args:?}");
        }
    }

    /// 0x006713D4 `GetCreatureById`, `JZ` at 0x006713DD: an owner that is not a creature has no rings searched, though it
    /// holds some, and the empty array is pushed all the same.
    #[test]
    fn get_creatures_in_melee_ring_0x006712f0_an_owner_not_a_creature_gets_an_empty_array() {
        use Value::{Float as F, Int as I, Object as O};
        let (mut w, area) = crate::test_support::world();
        let body = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().orientation = Vec3::Y;
        let mut ring = Ring::default();
        ring.body[0] = body;
        w.melee.by_target.insert(p, vec![ring]);
        assert!(creatures_in_ring(&w, p, 0.0, FULL_TURN, false, 0).is_empty());
        let got = run_in_melee_ring(&mut w, p, &[O(p), F(0.0), F(FULL_TURN), I(0)]).unwrap();
        assert!(pushed_ids(&got).is_empty());
        let got = run_in_melee_ring(&mut w, p, &[O(OBJECT_INVALID), F(0.0), F(FULL_TURN), I(0)]).unwrap();
        assert!(pushed_ids(&got).is_empty(), "no object at all");
    }

    /// 0x004D4D10 then 0x00671406, 0x0067141C: the owner's facing (the signed angle of its orientation from +Y) is added to
    /// both ends, so an arc is the owner's own: 0 to 9 is place 0 for an owner facing +Y and place 10 (90 to 99) for one
    /// facing +X, whose place 0 is at its left.
    #[test]
    fn get_creatures_in_melee_ring_0x006712f0_the_arc_is_from_the_owners_facing() {
        use Value::{Float as F, Int as I, Object as O};
        let (mut w, area) = crate::test_support::world();
        let (north, east) = (
            crate::test_support::creature(&mut w, area, 0, Vec3::ZERO),
            crate::test_support::creature(&mut w, area, 0, Vec3::ZERO),
        );
        let owner = ring_owner(&mut w, area, 0, &[&[(0, north), (10, east)]]);
        let ahead =
            |w: &mut World| pushed_ids(&run_in_melee_ring(w, owner, &[O(owner), F(0.0), F(9.0), I(0)]).unwrap());
        assert_eq!(ahead(&mut w), [north]);
        w.get_mut(owner).unwrap().orientation = Vec3::X;
        assert_eq!(ahead(&mut w), [east]);
        assert_eq!(creatures_in_ring(&w, owner, -90.0, -81.0, false, 0), [north]);
    }

    /// 0x006713F0 then 0x00671406, 0x0067141C: the angle added is `SignedAngleBetween`'s own, negative for an owner
    /// facing -X (near -90, not -90 itself: the exe's degrees per radian, 0x00AF0E50, is not exact), not one brought into
    /// 0 to 360, and the ring wraps the sums after (`WrapAngle` 0x007CAD20, closed at 360). An arc from the angle's
    /// negation starts on exactly 0, and one to 360 less the angle ends on exactly 360 (the float sum's error is at most
    /// half a step there): 0 to 360, the whole ring from place 0. The ends are taken from the angle so the sums are exact.
    #[test]
    fn get_creatures_in_melee_ring_0x006712f0_adds_the_signed_angle_before_the_ring_wraps() {
        use Value::{Float as F, Int as I, Object as O};
        let (mut w, area) = crate::test_support::world();
        let (first, half) = (
            crate::test_support::creature(&mut w, area, 0, Vec3::ZERO),
            crate::test_support::creature(&mut w, area, 0, Vec3::ZERO),
        );
        let owner = ring_owner(&mut w, area, 0, &[&[(0, first), (20, half)]]);
        w.get_mut(owner).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        let face = Vec3::new(-1.0, 0.0, 0.0).signed_angle_between(Vec3::Y);
        assert!(face < 0.0, "{face}");
        let (start, end) = (-face, 360.0 - face);
        assert_eq!((start + face, end + face), (0.0, FULL_TURN));
        let whole = run_in_melee_ring(&mut w, owner, &[O(owner), F(start), F(end), I(0)]).unwrap();
        assert_eq!(pushed_ids(&whole), [first, half]);
        assert_eq!(creatures_in_ring(&w, owner, start, end, false, 0), [first, half]);
    }

    /// 0x007CC6F9 (`JNC`, unsigned) through the command: a ring past the owner's count, or a negative one, finds nobody,
    /// and the empty array is pushed.
    #[test]
    fn get_creatures_in_melee_ring_0x006712f0_a_ring_out_of_range_pushes_an_empty_array() {
        use Value::{Float as F, Int as I, Object as O};
        let (mut w, area) = crate::test_support::world();
        let body = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let owner = ring_owner(&mut w, area, 0, &[&[(0, body)]]);
        for ring in [1, 7, -1, i32::MIN] {
            let got = run_in_melee_ring(&mut w, owner, &[O(owner), F(0.0), F(FULL_TURN), I(0), I(ring)]).unwrap();
            assert!(pushed_ids(&got).is_empty(), "{ring}");
        }
        let got = run_in_melee_ring(&mut w, owner, &[O(owner), F(0.0), F(FULL_TURN), I(0), I(0)]).unwrap();
        assert_eq!(pushed_ids(&got), [body]);
    }

    /// 0x00671434: the array is `MeleeRing::GetBodiesInArc`'s list, the perceived bodies on the arc's places each once in
    /// the order met, an empty place adding nothing.
    #[test]
    fn get_creatures_in_melee_ring_0x006712f0_pushes_the_bodies_in_the_arc_each_once_in_order() {
        use Value::{Float as F, Int as I, Object as O};
        let (mut w, area) = crate::test_support::world();
        let (a, b, out) = (
            crate::test_support::creature(&mut w, area, 0, Vec3::ZERO),
            crate::test_support::creature(&mut w, area, 0, Vec3::ZERO),
            crate::test_support::creature(&mut w, area, 0, Vec3::ZERO),
        );
        let owner = ring_owner(&mut w, area, 0, &[&[(3, b), (4, a), (5, b), (20, out)]]);
        let got = run_in_melee_ring(&mut w, owner, &[O(owner), F(27.0), F(72.0), I(0)]).unwrap();
        assert_eq!(pushed_ids(&got), [b, a]);
    }

    /// 0x0067143E `CMP [ESP+0x20],1 / JNZ`: with the flag exactly 1 the bodies ForScript_IsObjectHostile (0x0064BB40)
    /// answers false for, owner first, are removed (`RemoveAt` 0x004A62E0, the index kept), the hostile ones keeping their
    /// order; any other flag, 0 or 2, keeps them all.
    #[test]
    fn get_creatures_in_melee_ring_0x006712f0_only_a_flag_of_1_keeps_the_hostile_alone() {
        use Value::{Float as F, Int as I, Object as O};
        let (mut w, area) = crate::test_support::world();
        w.set_hostile(5, 6, true);
        let h1 = crate::test_support::creature(&mut w, area, 6, Vec3::ZERO);
        let f1 = crate::test_support::creature(&mut w, area, 5, Vec3::ZERO);
        let f2 = crate::test_support::creature(&mut w, area, 7, Vec3::ZERO);
        let h2 = crate::test_support::creature(&mut w, area, 6, Vec3::ZERO);
        // Two friends in a row: a removal does not step past the next body.
        let owner = ring_owner(&mut w, area, 5, &[&[(0, f1), (1, f2), (2, h1), (3, h2)]]);
        let with = |w: &mut World, flag: i32| {
            pushed_ids(&run_in_melee_ring(w, owner, &[O(owner), F(0.0), F(36.0), I(flag)]).unwrap())
        };
        assert_eq!(with(&mut w, 1), [h1, h2]);
        assert_eq!(with(&mut w, 0), [f1, f2, h1, h2]);
        assert_eq!(with(&mut w, 2), [f1, f2, h1, h2]);
        assert_eq!(with(&mut w, -1), [f1, f2, h1, h2]);
    }

    /// 0x006714AF, 0x006714F6: an object array is pushed, empty where nothing is found, and the command goes on (answers 0).
    #[test]
    fn get_creatures_in_melee_ring_0x006712f0_always_pushes_one_object_array() {
        use Value::{Float as F, Int as I, Object as O};
        let (mut w, area) = crate::test_support::world();
        let owner = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let got = run_in_melee_ring(&mut w, owner, &[O(owner), F(0.0), F(FULL_TURN), I(0)]).unwrap();
        assert!(
            matches!(got.as_slice(), [Value::Array(tag, items)] if *tag == crate::game::combat::OBJECTS && items.is_empty()),
            "{got:?}"
        );
    }
}

#[cfg(test)]
// The melee ring's slope contract (`CCCreature::RefreshMeleeRing` 0x006AC510): which places of a target's ring an
// attacker from outside the stand radius may take on sloped ground.
mod melee_ring_tests {
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::test_support::{creature, world};

    use crate::{
        game::combat::melee_ring::{
            RingWalls, melee_ring_spot, place_covered_by_circle, refresh_melee_ring as refresh_melee_rings,
            width_in_places,
        },
        scripting::commands::Functions,
        world::World,
    };

    /// The ring is refreshed through the whole ring clear (0x006AC659 taken), then the slope pass over its places (0x006AC7C1
    /// the count, 0x006AC7E0 not disabled, 0x006AC7FC not yet near-only, 0x006AC8BD the next place); the bounds checks
    /// (0x006AC7CC, 0x006AC7E8, 0x006AC804, 0x006AC8A2) pick a place by index, always in range here.
    ///
    /// The place a second attacker from the east, 5 m off, is given on the ring of a target standing at `target_z` at the
    /// origin, once a first has claimed and the target's update has refreshed its rings over ground whose cells stand where
    /// `cell_height` says (a wall nowhere); none where no place is left it.
    fn second_from_the_east(target_z: f32, cell_height: &dyn Fn(Vec2) -> f32) -> Option<Vec2> {
        let (mut w, area) = world();
        let target = creature(&mut w, area, 0, Vec3::new(0.0, 0.0, target_z));
        let first = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, target_z));
        let fits = |_: Vec2, _: f32| Some(0.0);
        melee_ring_spot(&mut Functions::new(&mut w), first, target, true, &fits).unwrap();
        let ring_clear = |_: Vec2, _: f32| true;
        let wedge_clear = |_: [Vec2; 3]| true;
        let walls = RingWalls {
            ring_clear: &ring_clear,
            wedge_clear: &wedge_clear,
            cell_height,
        };
        refresh(&mut w, target, &walls);
        let second = creature(&mut w, area, 0, Vec3::new(5.0, 0.5, target_z));
        melee_ring_spot(&mut Functions::new(&mut w), second, target, true, &fits)
    }

    fn refresh(w: &mut World, target: u32, walls: &RingWalls<'_>) {
        refresh_melee_rings(&mut Functions::new(w), target, super::Walls::Given(walls));
    }

    /// `RefreshMeleeRing` 0x006AC8B2 (the slope pass 0x006AC89D, `Vector3::Elevation` 0x004EE5A0 over the place's middle at its
    /// cell height, `GetCellHeight` 0x00A473A0): a place more than 60 degrees above the ring's centre is near-only, so an
    /// attacker from outside the stand radius is sent round to the level side, where on level ground it would stand on the
    /// near side.
    #[test]
    fn refresh_melee_ring_refuses_places_up_a_steep_slope() {
        let ledge = |height: f32| move |at: Vec2| if at.x > 0.2 { height } else { 0.0 };
        let level = second_from_the_east(0.0, &ledge(0.0)).unwrap();
        assert!(level.x > 0.0, "level ground: the near, east side");
        let steep = second_from_the_east(0.0, &ledge(4.0)).unwrap();
        assert!(steep.x < 0.0, "a 4 m ledge 1.8 m off: steeper than 60 degrees");
    }

    /// `RefreshMeleeRing` 0x006AC846 over `GetCellHeight` 0x00A473A0, which answers 0 where the area has no walk grid
    /// (0x00A473EA `FLDZ`): the slope pass reads such ground as z 0, so a target standing 4 m above it has no place an attacker
    /// from outside the stand radius may take on its near side, as over a real drop.
    #[test]
    fn refresh_melee_ring_reads_no_walk_grid_as_ground_at_zero() {
        let no_grid = |_: Vec2| 0.0;
        let at_zero = second_from_the_east(0.0, &no_grid).unwrap();
        assert!(at_zero.x > 0.0, "a target at z 0: level");
        let raised = second_from_the_east(4.0, &no_grid);
        assert!(raised.is_none_or(|p| p.x <= 0.0), "{raised:?}");
    }

    /// The bearing of a point from the origin, in degrees clockwise from +Y.
    fn bearing(p: Vec2) -> f32 {
        p.x.atan2(p.y).to_degrees().rem_euclid(360.0)
    }

    /// A target at the origin whose ring a first attacker from the south has claimed (so the ring is kept and refreshed), and
    /// the bodies it perceives, each where given.
    fn target_with_bodies(bodies: &[Vec3]) -> (World, u32, Vec<u32>) {
        let (mut w, area) = world();
        let target = creature(&mut w, area, 0, Vec3::ZERO);
        crate::test_support::set_health(&mut w, target, 10.0);
        let first = creature(&mut w, area, 0, Vec3::new(0.0, -5.0, 0.0));
        melee_ring_spot(&mut Functions::new(&mut w), first, target, true, &|_, _| Some(0.0)).unwrap();
        let ids: Vec<u32> = bodies
            .iter()
            .map(|&at| {
                let body = creature(&mut w, area, 0, at);
                crate::test_support::set_health(&mut w, body, 10.0);
                body
            })
            .collect();
        w.get_mut(target).unwrap().creature.perception.replace(ids.clone());
        (w, target, ids)
    }

    /// `RefreshMeleeRing` walks the owner's perceived set in ascending id (0x006AC8F8 the first, 0x006AC90A not the owner,
    /// 0x006AC91E a creature, 0x006AC971 the next), whatever order they were perceived in: of two bodies on the same spot the
    /// lower id keeps the places (`MarkPerceivedBody` 0x007CCA64, 0x007CCA70: an equal distance does not take a place) and the
    /// guard marks, so the higher, claiming a place itself, is turned away from the one under its own bearing. The ring is kept
    /// (0x006AC579, 0x006AC583) and its walls asked (0x006AC659, every place in range: 0x006AC67F, 0x006AC68A, 0x006AC69E,
    /// 0x006AC6A8, 0x006AC6CA, 0x006AC6F3, 0x006AC716, 0x006AC749, 0x006AC787; 0x006AC592 the static +Y) before the bodies.
    #[test]
    fn refresh_melee_ring_0x006ac510_marks_bodies_in_ascending_id() {
        let (mut w, target, ids) = target_with_bodies(&[Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)]);
        let (low, high) = (ids[0], ids[1]);
        w.get_mut(target).unwrap().creature.perception.replace([high, low]);
        refresh(&mut w, target, &RingWalls::open());
        let spot = melee_ring_spot(&mut Functions::new(&mut w), high, target, true, &|_, _| Some(0.0)).unwrap();
        assert!(
            (bearing(spot) - 90.0).abs() > 9.0,
            "the lower id holds the places east: {spot:?}"
        );
    }

    /// A perceived body keeps its places from one refresh to the next until the owner's perception loses it: `MeleeRing::ClearBody`
    /// (0x007CBC19) is called for that id alone, at `MarkPerceivedBody`'s head and by `UpdatePerception`'s loss
    /// (`MeleeRings::ClearBody` 0x007CBC50). One that dies still blocks its places (the refresh asks no death), and is let go once
    /// perception drops it. `ClearBody` walks every place of the ring (0x007CBBFA its count, 0x007CBC05, 0x007CBC1E and
    /// 0x007CBC41 the index in range).
    #[test]
    fn melee_ring_clear_body_0x007cbbf0_frees_a_body_only_when_perception_loses_it() {
        let (mut w, target, ids) = target_with_bodies(&[Vec3::new(1.0, 0.0, 0.0)]);
        let body = ids[0];
        w.get_mut(target).unwrap().active = true;
        refresh(&mut w, target, &RingWalls::open());
        crate::test_support::set_health(&mut w, body, 0.0);
        refresh(&mut w, target, &RingWalls::open());
        let area = w.get(target).unwrap().area;
        let second = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        let fits = |_: Vec2, _: f32| Some(0.0);
        let spot = melee_ring_spot(&mut Functions::new(&mut w), second, target, true, &fits).unwrap();
        assert!(
            (bearing(spot) - 90.0).abs() > 9.0,
            "the dead body still holds the east: {spot:?}"
        );
        let see = |_: &World, _: u32, _: u32| true;
        let rooms = |_: &World, _: u32| crate::world::rooms::RoomMask::ALL;
        let frame = crate::game::combat::perception::begin_perception(&mut w, &see, &rooms).unwrap();
        crate::game::combat::perception::perceive_one(
            &mut w,
            &frame,
            target,
            None,
            crate::game::combat::perception::Senses {
                view: &see,
                rooms: &rooms,
                sight: &see,
            },
        );
        assert!(!w.get(target).unwrap().creature.perception.perceives(body));
        refresh(&mut w, target, &RingWalls::open());
        let spot = melee_ring_spot(&mut Functions::new(&mut w), second, target, true, &fits).unwrap();
        assert!((bearing(spot) - 90.0).abs() < 9.0, "let go, the east is free: {spot:?}");
    }

    /// `MarkPerceivedBody` puts a body inside the radius on it (0x007CC934) only when its squared distance from the centre is
    /// above 1e-6 (0x007CC969): one within a millimetre of the centre stays there, and covers every place it faces, half the
    /// ring, so an attacker from the north is sent to the far side. The marking (0x007CCA10, 0x007CCA1F, 0x007CCA35, 0x007CCA41,
    /// 0x007CCA4D, 0x007CCA89, 0x007CCA8F) walks the places listed.
    #[test]
    fn mark_perceived_body_0x007cc870_leaves_a_body_at_the_centre_unclamped() {
        let (mut w, target, _) = target_with_bodies(&[Vec3::new(0.0005, 0.0, 0.0)]);
        refresh(&mut w, target, &RingWalls::open());
        let area = w.get(target).unwrap().area;
        let north = creature(&mut w, area, 0, Vec3::new(0.3, 5.0, 0.0));
        let spot = melee_ring_spot(&mut Functions::new(&mut w), north, target, true, &|_, _| Some(0.0)).unwrap();
        assert!(spot.x < 0.0, "the eastern half is covered: {spot:?}");
    }

    /// Where the area has no walk grid the grid's tests are not clear: `CircleClear` answers 0 (0x00A46FE0 no entry in the area's
    /// grid map, 0x00A46FEA no grid) and so does `TriangleClear` (0x00A4720E, 0x00A47218), so `RefreshMeleeRing` makes every
    /// place its arc leaves open near-only, and an attacker from outside the stand radius is given no place.
    #[test]
    fn refresh_melee_ring_without_a_walk_grid_leaves_no_place_from_afar() {
        let (mut w, target, _) = target_with_bodies(&[]);
        let not_clear = |_: Vec2, _: f32| false;
        let no_wedge = |_: [Vec2; 3]| false;
        let no_height = |_: Vec2| 0.0;
        let walls = RingWalls {
            ring_clear: &not_clear,
            wedge_clear: &no_wedge,
            cell_height: &no_height,
        };
        refresh(&mut w, target, &walls);
        let area = w.get(target).unwrap().area;
        let far = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(
            melee_ring_spot(&mut Functions::new(&mut w), far, target, true, &|_, _| Some(0.0)),
            None
        );
    }

    /// `MeleeRing::WidthInPlaces` (0x007CB9E0): 1 for place 0 and 2 more for each place after it that the circle about the ring's point on
    /// place 0's middle covers, up to the first it does not (0x007CBA6C). On a ring of radius 3 the places' near edges are 3 sin(9k - 4.5)
    /// degrees from that point: 0.235 m, 0.70 m, 1.15 m.
    #[test]
    fn melee_ring_width_in_places_counts_the_places_the_circle_reaches() {
        assert_eq!(width_in_places(Vec3::ZERO, 3.0, 0.2), 1);
        assert_eq!(width_in_places(Vec3::ZERO, 3.0, 0.24), 3);
        assert_eq!(width_in_places(Vec3::ZERO, 3.0, 1.0), 5);
        // Every place of the 40 covered (0x007CBA77's end): 1 + 2 * 39.
        assert_eq!(width_in_places(Vec3::ZERO, 3.0, 100.0), 79);
    }

    /// `MeleeRing::PlaceCoveredByCircle` (0x007CB790): a point inside the place's triangle is covered with no width; one outside it is
    /// covered only by a circle that reaches one of its edges.
    #[test]
    fn melee_ring_place_covered_by_circle_needs_an_edge_in_reach_or_the_point_inside() {
        let on = |deg: f32| Vec2::new(deg.to_radians().sin() * 3.0, deg.to_radians().cos() * 3.0);
        // The ring's arc bulges past the triangle's chord, so a point inside it is taken a little in from the radius.
        let inside = on(4.5) * 0.9;
        assert!(place_covered_by_circle(Vec2::new(0.0, 0.0), 3.0, 0, inside, 0.0));
        assert!(!place_covered_by_circle(Vec2::new(0.0, 0.0), 3.0, 2, on(4.5), 0.5));
        assert!(place_covered_by_circle(Vec2::new(0.0, 0.0), 3.0, 2, on(4.5), 0.8));
    }

    /// Fixture: The apr_base table (`TABLE_APPEARANCE`) and the appearance row given `MeleeRingUpdateAlways` 1 below (an ogre's, a dragon's).
    const APPEARANCES: i32 = 2;

    /// Fixture: always row.
    const ALWAYS_ROW: i32 = 5;

    /// apr_base with `MeleeRingUpdateAlways` 1 on [`ALWAYS_ROW`] and nothing else.
    const ALWAYS_ROWS: crate::test_support::Tables = crate::test_support::Tables {
        floats: &[(APPEARANCES, "MeleeRingUpdateAlways", ALWAYS_ROW, 1.0)],
        ..crate::test_support::Tables::NONE
    };

    /// `RefreshMeleeRing` 0x006AC510 walks every creature's rings and refreshes one that is UpdateAlways (0x006AC583) with no claimant
    /// (`MeleeRing::Clear` 0x007CBDD0 empties only the others): a body standing east of such a target is on its ring before anyone has
    /// claimed it, so the first attacker from the east is turned away from the place under it; a target of another appearance has no ring
    /// yet and gives the attacker that place.
    #[test]
    fn refresh_melee_ring_0x006ac510_refreshes_an_update_always_ring_before_any_claim() {
        /// Fixture: target health.
        const TARGET_HEALTH: f32 = 10.0;
        const EAST_OF_TARGET: Vec3 = Vec3::new(1.0, 0.0, 0.0);
        /// Fixture: attacker at.
        const ATTACKER_AT: Vec3 = Vec3::new(5.0, 0.0, 0.0);
        /// Fixture: The bearing of the east, in degrees clockwise from +Y, and how far an attacker may stand from it to be "under the body".
        const EAST: f32 = 90.0;
        /// Fixture: under the body.
        const UNDER_THE_BODY: f32 = 9.0;
        let run = |appearance: i32| {
            let (mut w, area) = world();
            let target = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(target).unwrap().appearance = appearance;
            crate::test_support::set_health(&mut w, target, TARGET_HEALTH);
            let body = creature(&mut w, area, 0, EAST_OF_TARGET);
            crate::test_support::set_health(&mut w, body, TARGET_HEALTH);
            w.get_mut(target).unwrap().creature.perception.replace([body]);
            let attacker = creature(&mut w, area, 0, ATTACKER_AT);
            let mut f = Functions::new(&mut w);
            f.data = Some(&ALWAYS_ROWS);
            refresh_melee_rings(&mut f, target, super::Walls::Given(&RingWalls::open()));
            melee_ring_spot(&mut f, attacker, target, true, &|_, _| Some(0.0)).unwrap()
        };
        assert!(
            (bearing(run(0)) - EAST).abs() < UNDER_THE_BODY,
            "no ring yet: the place under the body"
        );
        assert!(
            (bearing(run(ALWAYS_ROW)) - EAST).abs() > UNDER_THE_BODY,
            "the body's places are held"
        );
    }
}
