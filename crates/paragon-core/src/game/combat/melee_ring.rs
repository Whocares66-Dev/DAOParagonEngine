//! A creature's melee rings: the places round it that its melee attackers stand on. The ring answers "where may this
//! attacker stand to strike this creature" and remembers who took each place; it decides nothing about the fight.
//!
//! Each creature holds its own rings (`MeleeRings`, the vector at `CCCreature+0xB44`, [`MeleeRings`]): ring 0 round its
//! body, rings 1 to 9 round the model nodes its appearance's `meleering1` to `meleering9` rows name. A ring
//! (`MeleeRing` 0x007CBF30, [`Ring`]) is a circle of 40 places of 9 degrees, place i from 9i degrees clockwise from +Y,
//! fixed to the world; its radius is the creature's personal space (or the row's `Radius`) + 1.2 + 0.1; each place
//! ([`Place`]) records whether the ring's disabled arc or a wall closes it, the perceived body standing on it, and the
//! attacker claiming it with that claim's margin.
//!
//! What happens, in order:
//! 1. The build (`CCCreature::CreateMeleeRings` 0x006AC2A0, at the model's load and at every appearance change,
//!    [`create_melee_rings`]): the old rings go, claims and marks with them; ring 0 from the appearance row, rings 1 to
//!    9 from tables 125 to 133 at the same row; then the centres.
//! 2. The centres (`CCCreature::UpdateMeleeRingCentre` 0x006A3060, [`update_melee_ring_centre`]): each frame from the
//!    client update for a shown creature, from the refresh for one not shown.
//! 3. The refresh, the owner's own update (`CCCreature::RefreshMeleeRing` 0x006AC510, [`refresh_melee_ring`]): a ring
//!    nobody claims that is not update-always is emptied; any other has its disabled arc marked from the owner's facing
//!    now, its walls and slopes marked near-only, and the bodies its owner perceives marked on it.
//! 4. A claim (the target's `MeleeRingSpot`, slot 38, 0x006A8EE0, [`melee_ring_place`]), asked by the melee approach at
//!    each update and once by the swing: the attacker's places on this target released, the rings tried nearest edge
//!    first, on each the place under the attacker's bearing and then -1, +1, -2, +2, the first free run whose stand
//!    point fits taken and marked.
//! 5. The release (`CCCreature::ReleaseMeleeRingClaim` 0x006A3610, [`release_melee_ring_claim`]), from the shared end
//!    of every command ([`World::end_shared_creature`]): the attacker's claims on the rings of the command's object 0.
//! 6. The scripts' reads: GetMeleeRingPosition ([`ring_centre`]) and GetCreaturesInMeleeRing ([`creatures_in_ring`]).
//!
//! A creature never given its model has no rings, as in the exe (an empty vector): every creature in play is built at
//! its load (`OnCreated`). In a test build alone a fixture's creature has its rings built at the first ask that can
//! write them, the claim, the refresh or the read through `built_ring_centre`, as the build would have made them.
//!
//! `Stall`, `within_band`, `on_place` and `in_melee_reach` are the approach's and the creature's rules, kept here
//! beside the ring the approach walks to.

mod approach;
pub use approach::{Stall, in_melee_reach, on_place, within_band};
mod claim;
pub use claim::{RingFit, claimants, melee_place, melee_ring_place, release_melee_ring_claim, with_own_stamp_lifted};
mod geometry;
pub use geometry::{point_in_triangle, ring_facing};
mod model;
pub use model::{create_melee_rings, update_melee_ring_centre, update_melee_ring_centres_shown, update_ring_centres};
mod refresh;
pub(crate) use refresh::clear_body;
pub use refresh::{RingWalls, Walls, refresh_melee_ring};

use self::geometry::{
    FULL_TURN, PLACES, arc_length, body_places, ceil_to_place, floor_to_place, place_of_point, ring_radius, run_half,
    stand_point, stand_radius, wrap_angle, wrap_place_index,
};
use crate::game::combat::attack::line_of_sight;
use crate::game::combat::hostile_to;
use crate::math::{Vec2, Vec3};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;
#[cfg(test)]
pub use claim::melee_ring_spot;
#[cfg(test)]
pub(crate) use refresh::refresh_bodies;

/// The share of the clamped `MeleeRingOffset` ring 0 keeps as its offset (+0x24): the double at `0x00B0F500`,
/// multiplied at 0x006AC39E by `CreateMeleeRings` (the same double `SetupMovementPath` scales the personal space by,
/// [`crate::ai::movement::path_search::RADIUS_FACTOR`]).
pub(crate) const OFFSET_SHARE: f32 = 0.6;

const MOST_RINGS: i32 = 9;

/// Places each side of a claimed run that are marked as its margin: `MarkMargin` (0x007CB920) takes the larger of two
/// statics, both 1 (0x00C111D0, 0x00C111CC), and its loops run to it inclusive, so two places outward from each end.
const MARGIN: i32 = 2;

/// The squared distance from a ring's centre at or below which `MarkPerceivedBody` leaves a body's point where it is
/// (the float at 0x00B23120, compared at 0x007CC95E; [`Ring::mark_perceived_body`]).
const NEAR_CENTRE: f32 = 1e-6;

/// A place's body distance when none stands on it: the float 65505.0 at 0x00B07ECC that `MeleeRing::BuildPlaces`
/// (0x007CB400) starts every place with (+0x10, 0x007CB572 and 0x007CB5CA).
const NO_BODY: f32 = 65505.0;

/// One place of a ring, as `MeleeRing::BuildPlaces` (0x007CB400) makes each of the 40: whether the ring's disabled arc
/// closes it (+8) and whether a wall or a slope leaves it to an attacker already inside the stand distance alone (+9,
/// near-only); the perceived body standing on it (+0xC) with its distance from the centre (+0x10) and that body's guard
/// mark (+0x14); the attacker claiming it (+0x18) and the attacker whose claim's margin it is (+0x1C).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    disabled: bool,
    near_only: bool,
    body: u32,
    body_distance: f32,
    guard: u32,
    claim: u32,
    margin: u32,
}

impl Place {
    /// A place as `BuildPlaces` makes it and `MeleeRing::Clear` (0x007CBDD0) puts it back: open, no body, no mark.
    const EMPTY: Self = Self {
        disabled: false,
        near_only: false,
        body: OBJECT_INVALID,
        body_distance: NO_BODY,
        guard: OBJECT_INVALID,
        claim: OBJECT_INVALID,
        margin: OBJECT_INVALID,
    };

    /// [`place_free`] of this place for `attacker`.
    fn free_to(&self, attacker: u32, near_ok: bool) -> bool {
        let holders = [self.body, self.guard, self.margin, self.claim];
        place_free(self.disabled, self.near_only, holders, attacker, near_ok)
    }
}

/// One ring's row, as the build reads it once from the appearance (ring 0, apr_base) or the meleering table (rings 1 to
/// 9).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct RingData {
    /// `PerSpace` (ring 0) or `Radius`, before the 1.2 + 0.1.
    space: f32,
    /// The centre's offset along the facing (+0x24): ring 0's clamped `MeleeRingOffset` times [`OFFSET_SHARE`], 0 for
    /// the others.
    offset: f32,
    /// The disabled arc, degrees from the owner's facing (`MeleeRingDisabledStart`, `MeleeRingDisabledEnd`).
    start: f32,
    end: f32,
    /// `MeleeRingUpdateAlways` (+0x28): a ring refreshed with no claimant.
    always: bool,
    /// The node the ring is centred on (`CrustID`); 0 for ring 0.
    crust: i32,
}

impl RingData {
    /// A disabled arc of a whole turn or more: the claim refuses the ring at once (0x007CC2E2) and the strike point
    /// passes it over (0x007CC259). One not a number goes on (the unordered compare).
    fn closes_ring(&self) -> bool {
        arc_length(self.start, self.end) >= FULL_TURN
    }
}

/// One ring (`MeleeRing`, 0x50 bytes, 0x007CBF30): its stored centre (+0..+0xC, which only [`update_melee_ring_centre`]
/// writes) and radius (+0x10), its row, the attackers holding a claim (the list at +0x30, in the order they claimed)
/// and its 40 places.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    centre: Vec3,
    radius: f32,
    row: RingData,
    claimants: Vec<u32>,
    places: [Place; PLACES],
}

impl Default for Ring {
    fn default() -> Self {
        Self::new(RingData::default())
    }
}

impl Ring {
    /// A ring of `row` as the build makes it (`MeleeRing::BuildPlaces` 0x007CB400): its radius from the row's space,
    /// every place empty, centred at the origin until its centre is made.
    fn new(row: RingData) -> Self {
        Self {
            centre: Vec3::ZERO,
            radius: ring_radius(row.space),
            row,
            claimants: Vec::new(),
            places: [Place::EMPTY; PLACES],
        }
    }

    fn distance_from(&self, from: Vec3) -> f32 {
        from.distance(self.centre) - self.radius
    }

    /// No claimant (the list at +0x30 empty, 0x006AC579): the refresh empties such a ring unless it is update-always.
    fn unclaimed(&self) -> bool {
        self.claimants.is_empty()
    }

    /// The near-only marks of every place, for the bodies' walk ([`body_places`]).
    fn near_only_marks(&self) -> [bool; PLACES] {
        self.places.map(|p| p.near_only)
    }

    /// `MeleeRing::ReleaseClaim` `0x007CC000`: every place the attacker claims and its margin
    /// (`MeleeRing::ClearClaimMargin` 0x007CB1C0, the places whose +0x1C is the id) go free, and it leaves the
    /// claimants.
    fn release_claim(&mut self, attacker: u32) {
        for place in &mut self.places {
            if place.claim == attacker {
                place.claim = OBJECT_INVALID;
            }
            if place.margin == attacker {
                place.margin = OBJECT_INVALID;
            }
        }
        self.claimants.retain(|h| *h != attacker);
    }

    /// Marks `MARGIN` places outward from `low` downward and `high` upward where `slot` is still `OBJECT_INVALID`.
    fn mark_edge_places(&mut self, low: i32, high: i32, id: u32, slot: impl Fn(&mut Place) -> &mut u32) {
        for p in (0..MARGIN).map(|k| low - k).chain((0..MARGIN).map(|k| high + k)) {
            let field = slot(&mut self.places[wrap_place_index(p) as usize]);
            if *field == OBJECT_INVALID {
                *field = id;
            }
        }
    }

    /// `MeleeRing::MarkClaimMargin` (0x007CB870): `id` as the margin (+0x1C) of `MARGIN` places from `from` downward,
    /// then of `MARGIN` from `to` upward (each loop 0 to `s_claimMarginPlaces`, 1 at 0x00C111CC, inclusive), each index
    /// through `WrapPlaceIndex` (0x007CAFF0), written only where the margin is free (-1, 0x007CB89C and 0x007CB8EF).
    fn mark_claim_margin(&mut self, from: i32, to: i32, id: u32) {
        self.mark_edge_places(from, to, id, |place| &mut place.margin);
    }

    /// A perceived body on place `p` at `distance` from the centre (`MarkPerceivedBody` 0x007CC870): it takes a place
    /// no body stands on whatever its distance (0x007CCA61 `CMP [ECX+0xC], -1`), or one whose body is farther
    /// (0x007CCA66..0x007CCA70: strictly, so the body marked first keeps a tie; a distance not a number takes no held
    /// place), and any claim, margin and guard mark there is gone either way (0x007CCA80..0x007CCA86).
    fn mark_body(&mut self, p: usize, who: u32, distance: f32) {
        let place = &mut self.places[p];
        if place.body == OBJECT_INVALID || distance < place.body_distance {
            place.body = who;
            place.body_distance = distance;
        }
        place.claim = OBJECT_INVALID;
        place.margin = OBJECT_INVALID;
        place.guard = OBJECT_INVALID;
    }

    /// `MeleeRing::ClearBody` (0x007CBBF0): only `who`'s marks go, each place it stood on back to no body (0x007CBC19:
    /// distance 65505.0, body -1), then its guard marks (`ClearBodyMargin` 0x007CB200); every other body's stay.
    fn clear_body(&mut self, who: u32) {
        for place in &mut self.places {
            if place.body == who {
                place.body = OBJECT_INVALID;
                place.body_distance = NO_BODY;
            }
            if place.guard == who {
                place.guard = OBJECT_INVALID;
            }
        }
    }

    /// `MeleeRing::Clear` (0x007CBDD0), as a ring with no claimant gets it: every place back as `BuildPlaces` made it,
    /// its disabled byte (+8, 0x007CBE17), near-only mark (+9, 0x007CBE2E), body (+0xC, distance +0x10,
    /// 0x007CBE45..0x007CBE4B), guard (+0x14), claim (+0x18) and margin (+0x1C) marks (0x007CBE61..0x007CBE92) gone.
    fn clear(&mut self) {
        self.places = [Place::EMPTY; PLACES];
    }

    /// `MeleeRing::ClearDisabled` (0x007CB180) then `MeleeRing::MarkDisabledArc` (0x007CB240), from the refresh with
    /// the owner's facing `face` now ([`disabled_places`]): the arc a claim meets until the owner's next refresh.
    fn mark_disabled_arc(&mut self, face: f32) {
        for (place, closed) in self.places.iter_mut().zip(disabled_places(&self.row, face)) {
            place.disabled = closed;
        }
    }

    /// `MeleeRing::MarkPerceivedBody` (0x007CC870) of one perceived creature at `at`, `space` its PersonalSpace: its
    /// old marks taken off first (`ClearBody`, 0x007CC8A5); its point at the ring's height (`PointAtRingHeight`
    /// 0x007CAF30) and its distance from the centre; inside the stored radius and more than a millimetre from the
    /// centre the point is put on the radius; then the places [`body_places`] lists for that point (none: nothing more,
    /// 0x007CCA1F) each take it where no body stands or it is nearer the centre than the body there
    /// ([`Ring::mark_body`]), every listed place losing its claim, margin and guard marks, and its guard marks
    /// (`MarkMargin` 0x007CB920) on the free places beyond a span of the list's count n, symmetric about the place of
    /// the point as it stood (not put on the radius), h = (n - 1) >> 1: from p - h - 1 and p + h + 1, `MARGIN` places
    /// outward each.
    fn mark_perceived_body(&mut self, who: u32, at: Vec3, space: f32) {
        self.clear_body(who);
        let centre = self.centre.xy();
        let level = Vec3::new(at.x, at.y, self.centre.z);
        // The point less the centre (`SUBPS` 0x007CC8C2), its squares summed on the x87 stack and stored as a float
        // (0x007CC8EB), the root stored as a float (0x007CC8F8): `distance_squared` and `distance` as they work it.
        let squared = level.distance_squared(self.centre);
        let distance = level.distance(self.centre);
        // Put on the radius only where the distance is below the stored radius (0x007CC92D `FCOMPP`, `TEST AH, 0x41`:
        // not on it, not a number) and the squared distance, summed again the same way (0x007CC956), above 1e-6
        // (0x007CC95E): the centre plus the radius times the difference made unit (`Vector3::Normalized` 0x00451A30),
        // each product stored as a float (0x007CC993..0x007CC9A3) and added to the centre (`ADDPS` 0x007CC9C4).
        let point = if distance < self.radius && squared > NEAR_CENTRE {
            self.centre + (level - self.centre).normalized() * self.radius
        } else {
            level
        };
        let near = self.near_only_marks();
        let count = body_places(centre, self.radius, point.xy(), space, &near, |p| {
            self.mark_body(p, who, distance);
        });
        if count == 0 {
            return;
        }
        // `PlaceOfPoint` (0x007CCA98) of the point at the ring's height as it stood (ESP+0x54, the `PointAtRingHeight`
        // result).
        let place = place_of_point(centre, at.xy()) as i32;
        let h = (count - 1) >> 1;
        // 0x007CCA9D to 0x007CCAB3. The run ends where a place faces away, about a quarter turn each way, so h is near
        // 10 at most and the guard places within one wrap of the ring.
        self.mark_margin(place - h - 1, place + h + 1, who);
    }

    /// `MeleeRing::MarkMargin` (0x007CB920): `id` as the guard mark (+0x14) of `MARGIN` places from `low` downward,
    /// then of `MARGIN` from `high` upward (the larger of `s_markMarginPlaces` 0x00C111D0 and `s_claimMarginPlaces`
    /// 0x00C111CC, both 1, plus one each side), each index through `WrapPlaceIndex` (0x007CAFF0), written only where
    /// the guard is free (-1, 0x007CB95C and 0x007CB9AF).
    fn mark_margin(&mut self, low: i32, high: i32, id: u32) {
        self.mark_edge_places(low, high, id, |place| &mut place.guard);
    }

    /// `MeleeRing::Claim` (0x007CC2B0) up to its marks: the place under the attacker, then -1, +1, -2, +2, ..., the
    /// first whose run is free to the attacker and whose stand point fits. A disabled arc of a full turn or more
    /// answers none at once; one not a number goes on (0x007CC2E2 `TEST AH, 0x1`: only an ordered 360 or more leaves).
    /// The places' disabled marks are the owner's last refresh's ([`Ring::mark_disabled_arc`]).
    ///
    /// Left, none of it seen in the game:
    /// - 0x007CC453 (`JBE`): the exe's counter runs to 41, and its 41st try, c0 + 20, is the place of the 40th, c0 - 20
    ///   (`WrapPlaceIndex` 0x007CAFF0), which has just failed on the same ring; the walk here ends at 40.
    /// - 0x007CC464: the found place is never -1, c0 being one of the 40 (`PlaceOfPoint` 0x007CAF60) and the offset
    ///   within 20.
    /// - 0x007CC3CF, 0x007CC48E: the fall back to the static default place (0x00C35568) needs an index past the ring's
    ///   count, which a wrapped index of a built ring of 40 never is.
    /// - `MeleeRing::RunFree` (0x007CB010) tests c + k before c - k and stops at the first place taken; `PlaceFree`
    ///   (0x007CAED0) only reads, so the order is not seen and the run is tested here from c - m up.
    fn find_place(&self, attacker: &Attacker, fits: &dyn Fn(Vec2) -> Option<f32>) -> Option<Found> {
        if self.row.closes_ring() {
            return None;
        }
        let centre = self.centre.xy();
        // The stand radius and the run's width in places.
        let den = stand_radius(self.radius, attacker.space, attacker.offset);
        let half = run_half(self.centre, self.radius, attacker.space, den);
        // The attacker at the ring's height (`PointAtRingHeight` 0x007CAF30) less the centre (`SUBPS` 0x007CC346), its
        // squares summed and stored as a float, the root stored as a float (0x007CC34E..0x007CC388): the distance in
        // plan.
        let dist = attacker.at.xy().distance(centre);
        // The byte argument `nearOK` is the claim's own dist < den (0x007CC38C..0x007CC39D, `TEST AH, 0x41`: false
        // where either is not a number), the distance and the stand radius the two radii (0x007CC425, 0x007CC42D).
        let near_ok = den > dist;
        let under = place_of_point(centre, attacker.at.xy()) as i32;
        (0..PLACES as i32).find_map(|n| {
            // `WrapPlaceIndex` (0x007CAFF0): the candidate is within 20 of [0, 40] and the run within 19 of it, one
            // wrap each way.
            let place = wrap_place_index(under + candidate_offset(n));
            let free =
                (-half..=half).all(|k| self.places[wrap_place_index(place + k) as usize].free_to(attacker.id, near_ok));
            if !free {
                return None;
            }
            let point = stand_point(self.centre, self.radius, place as usize, dist, den, near_ok, fits)?;
            Some(Found { place, half, point })
        })
    }

    /// The claim's marks (0x007CC4B5 to 0x007CC4D2): the run claimed by the attacker, its margin from the place below
    /// the run and the place above it, and the attacker listed last among the claimants. The plain `push_back` cannot
    /// list it twice, the only caller (`MeleeRings::ClaimNearest` 0x007CC5B0) having released it on this container
    /// first (0x007CC5E5).
    fn take(&mut self, found: &Found, attacker: u32) {
        for k in -found.half..=found.half {
            self.places[wrap_place_index(found.place + k) as usize].claim = attacker;
        }
        self.mark_claim_margin(found.place - found.half - 1, found.place + found.half + 1, attacker);
        self.claimants.push(attacker);
    }
}

/// The n-th candidate place's offset from the one under the attacker, in `MeleeRing::Claim`'s order (0x007CC2B0): 0,
/// -1, +1, -2, +2, ...
fn candidate_offset(n: i32) -> i32 {
    if n == 0 {
        0
    } else if n % 2 == 1 {
        -((n + 1) / 2)
    } else {
        n / 2
    }
}

/// The attacker as a claim sees it: its id, where it stands, its own personal space (its slot 39, which
/// `CCCreature::MeleeRingSpot` 0x006A8EE0 reads at 0x006A8F47: the space a caller passes is never read) and its own
/// ring 0's offset (+0x24).
#[derive(Clone, Copy, Debug)]
struct Attacker {
    id: u32,
    at: Vec3,
    space: f32,
    offset: f32,
}

/// A place a claim found on a ring: the place under the run's middle, the run's places each side of it, and the stand
/// point.
#[derive(Clone, Copy, Debug)]
struct Found {
    place: i32,
    half: i32,
    point: Vec3,
}

/// A creature's melee rings (`MeleeRings`, the vector held at `CCCreature+0xB44`, 0x007CCC00): ring 0 round its body,
/// then one round each node its appearance's meleering rows name. Empty until its model is built
/// ([`create_melee_rings`]). Nothing of them is saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeleeRings {
    rings: Vec<Ring>,
}

impl MeleeRings {
    /// Whether the build has made them (`CCCreature+0xB48` not null).
    pub fn built(&self) -> bool {
        !self.rings.is_empty()
    }

    /// Each usable ring's `(centre, radius)` in ring order (rings whose disabled arc is under a full turn).
    pub fn usable_centres(&self) -> impl Iterator<Item = (Vec3, f32)> + '_ {
        self.rings
            .iter()
            .filter(|ring| !ring.row.closes_ring())
            .map(|ring| (ring.centre, ring.radius))
    }

    /// The nearest usable ring's `(centre, radius)` from `from`, matching [`nearest_usable_ring`].
    pub fn nearest_usable(&self, from: Vec3) -> Option<(Vec3, f32)> {
        self.rings
            .iter()
            .filter(|ring| !ring.row.closes_ring())
            .map(|ring| (ring.distance_from(from), ring))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, ring)| (ring.centre, ring.radius))
    }

    /// `MeleeRings::ReleaseClaim` (0x007CC060): `MeleeRing::ReleaseClaim` (0x007CC000, [`Ring::release_claim`]) on each
    /// ring. That is all it does: a ring left with no claimant keeps its bodies, guard and near-only marks until its
    /// owner's next refresh empties it, so a claim made in between (the choice's own release at 0x007CC5E5, then its
    /// claim) still sees them.
    fn release(&mut self, attacker: u32) {
        for ring in &mut self.rings {
            ring.release_claim(attacker);
        }
    }

    /// `MeleeRings::ClearBody` (0x007CBC50): `who` taken off every ring ([`Ring::clear_body`]).
    fn clear_body(&mut self, who: u32) {
        for ring in &mut self.rings {
            ring.clear_body(who);
        }
    }

    /// The rings in the order a claim and the strike point try them (`0x007CBCA0`, the sort `0x007CC0B0`): by the
    /// distance from `from` to the centre (z too) less the radius, nearest first, ties in ring order (the sort is
    /// stable).
    fn nearest_first(&self, from: Vec3) -> impl Iterator<Item = usize> {
        // Ring 0 and at most one ring from each of the additional ring tables.
        let mut order = [(0, 0.0f32); MOST_RINGS as usize + 1];
        let count = self.rings.len();
        for (i, ring) in self.rings.iter().enumerate() {
            order[i] = (i, ring.distance_from(from));
        }
        order[..count].sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        order.into_iter().take(count).map(|(i, _)| i)
    }
}

/// The rings of `creature`, none for an object that is not a creature or one whose model was never built.
fn rings_of(world: &World, creature: u32) -> Option<&MeleeRings> {
    world.creature(creature).map(|o| &o.melee_rings).filter(|r| r.built())
}

/// The rings of `creature` to change, none for an object that is not a creature.
fn rings_of_mut(world: &mut World, creature: u32) -> Option<&mut MeleeRings> {
    world.creature_mut(creature).map(|o| &mut o.melee_rings)
}

/// Component-ref form of [`striking_point`].
pub fn strike_point_of(
    object: &crate::world::state::object::Object,
    place: &crate::world::state::object::place::Place,
    model: Option<&crate::world::state::object::model_state::ModelState>,
    creature: Option<&crate::game::combat::CreatureData>,
    from: Vec3,
) -> Vec3 {
    match object.kind {
        ObjectType::Creature => creature
            .map(|c| &c.melee_rings)
            .filter(|r| r.built())
            .and_then(|r| r.nearest_usable(from))
            .map_or(place.position, |(centre, _)| centre),
        ObjectType::Placeable => model.map_or(place.position, |m| line_of_sight::placeable_strike_point(m, place)),
        _ => place.position,
    }
}

/// A creature's slot 29 point as asked with `from` (`CCCreature` slot 29, `CCCreature::GetStrikePoint` `0x006A4EA0`,
/// DAOLib dev/TURN_BASED.md): its position, overridden by the centre of the nearest usable ring
/// ([`nearest_usable_ring`]); the position where none is usable. One source with the rings the approach claims. A
/// placeable's slot 29 is its own (`CCPlaceable::GetStrikePoint` 0x0074D580,
/// [`crate::game::combat::attack::line_of_sight::placeable_strike_point`]); every other object keeps the base
/// `CCObject::GetStrikePoint` (0x0069A090): its position (+0x120..+0x128), whatever `from` is.
pub fn striking_point(world: &World, target: u32, from: Vec3) -> Vec3 {
    let (Some(t), Some(t_place)) = (world.get(target), world.place(target)) else {
        return from;
    };
    strike_point_of(t, t_place, world.model_state(target), world.creature(target), from)
}

/// `MeleeRings::NearestUsableRing` (0x007CC1A0) as [`striking_point`] takes it: the centre and radius of the first of
/// `target`'s rings in the order of `|from - centre| - radius` (the sort `0x007CBCA0`, as the claim's) whose disabled
/// arc is under a whole turn (`MeleeRing::ArcLength` `0x007CAD50`, 0x007CC259..0x007CC269); none where no ring is
/// usable.
pub fn nearest_usable_ring(world: &World, target: u32, from: Vec3) -> Option<(Vec3, f32)> {
    rings_of(world, target)?.nearest_usable(from)
}

/// The places a ring's disabled arc closes (`MeleeRing::MarkDisabledArc` `0x007CB240`; `FloorToPlace` `0x007CAE30`
/// floors the start, `CeilToPlace` `0x007CAE80` ceils the count; the indices wrap by [`wrap_place_index`]
/// `0x007CAFF0`), the facing `face` a bearing: ceil(span / 9) from floor(wrap360(Start + F) / 9), span = End - Start (+
/// 360 if negative). A span of 360 or more is not refused here: its count is 40 or more and closes every place, unless
/// the count's low dword is under 40 (a span past 9 * 2^32, or one `CeilToPlace` gives 0 for, infinite or past 64
/// bits), which closes only that many. Whether the ring is used at all is the claim's own test (`0x007CC2B0`,
/// [`RingData::closes_ring`]).
fn disabled_places(data: &RingData, face: f32) -> [bool; PLACES] {
    let span = arc_length(data.start, data.end);
    let mut closed = [false; PLACES];
    let first = floor_to_place(wrap_angle(data.start + face));
    // The end is the first place plus the count in 32 bits (0x007CB2AB), compared unsigned (0x007CB2B0, 0x007CB2D5): a
    // negative span's count, near 2^32, either wraps the end below the first place, closing none, or runs on past every
    // place. No more than 40 are distinct, so the walk stops there.
    let end = first.wrapping_add(ceil_to_place(span));
    for index in (first..end).take(PLACES) {
        closed[wrap_place_index(index as i32) as usize] = true;
    }
    closed
}

/// `MeleeRing::PlaceFree` (0x007CAED0): a place is free to `attacker` when it is not in the disabled arc (+8,
/// 0x007CAED4), not near-only (+9) unless `near_ok` (the claim's `dist < den`, the attacker inside the stand radius,
/// `MeleeRing::Claim` 0x007CC2B0), and each of its `holders` — the perceived body (+0xC), guard (+0x14), margin (+0x1C)
/// and claim (+0x18) — is nobody or the attacker itself.
fn place_free(disabled: bool, near: bool, holders: [u32; 4], attacker: u32, near_ok: bool) -> bool {
    !disabled && (!near || near_ok) && holders.iter().all(|&h| h == OBJECT_INVALID || h == attacker)
}

/// GetMeleeRingPosition's answer (`0x0066CAC0`): the stored centre of `creature`'s ring `ring` (its +0..+8, read at
/// 0x0066CB54..0x0066CB61), as [`update_melee_ring_centre`] last made it; none for an object that is not a creature
/// (the `JZ` at 0x0066CB2C) or an index not below the ring count, compared unsigned (the `JNC` at 0x0066CB4C), the
/// script's (0, 0, 0). A creature whose rings were never built has none.
pub fn ring_centre(world: &World, creature: u32, ring: i32) -> Option<Vec3> {
    rings_of(world, creature)?
        .rings
        .get(ring as u32 as usize)
        .map(|r| r.centre)
}

/// [`ring_centre`] of a fixture's creature, its rings built at the ask where it was never given its model.
#[cfg(test)]
pub(crate) fn built_ring_centre(world: &mut World, tables: &dyn Data, creature: u32, ring: i32) -> Option<Vec3> {
    build_if_never_built(world, tables, creature);
    ring_centre(world, creature, ring)
}

/// `GetCreaturesInMeleeRing` (0x006712f0): the bodies standing on `owner`'s ring `ring` from `start` to `end` degrees
/// **from the owner's facing** (the handler adds the signed angle between the owner's forward vector and +Y to both
/// ends, then asks `MeleeRings::GetBodiesInArc` 0x007CC6E0, which answers nothing for a ring that does not exist).
/// `MeleeRing::GetBodiesInArc` (0x007CC4F0) wraps both ends to [0, 360] (`WrapAngle` 0x007CAD20, closed at 360), takes
/// `ceil(ArcLength / 9)` places (`ArcLength` 0x007CAD50: the end less the start, 360 more where the end is below it, so
/// equal ends are no place) from `floor(start / 9)` (`FloorToPlace` 0x007CAE30, `CeilToPlace` 0x007CAE80,
/// `WrapPlaceIndex` 0x007CAFF0), and lists each place's perceived body (+0x0C, which the refresh marks), each once.
/// These are the creatures its owner perceives standing there, not those holding a place to attack from (DAOLib
/// dev/TURN_BASED.md, "GetCreaturesInMeleeRing"); a ring nobody claims has none unless it is update-always
/// (`MeleeRing::Clear` 0x007CBDD0). The angles run clockwise like the places' bearings. The hostile ones only where
/// asked (`IsObjectHostile`).
pub fn creatures_in_ring(world: &World, owner: u32, start: f32, end: f32, hostile_only: bool, ring: i32) -> Vec<u32> {
    let Ok(ring) = usize::try_from(ring) else {
        return Vec::new();
    };
    // The owner as `GetCreatureById` (0x005D58C0, called at 0x006713D4) answers it: anything not a creature skips the
    // search (`JZ` at 0x006713DD) and the empty list is pushed.
    let (Some(_), Some(o)) = (
        world.get(owner).filter(|o| o.kind == ObjectType::Creature),
        world.place(owner),
    ) else {
        return Vec::new();
    };
    let Some(ring) = rings_of(world, owner).and_then(|r| r.rings.get(ring)) else {
        return Vec::new();
    };
    // The signed angle (0x006713F0), from -180 to 180, added to each end as a float (0x00671406, 0x0067141C) before the
    // ring wraps the sums: a facing wrapped first would put a sum the exe has at 0 on the closed range's 360 (an arc
    // from a negative facing's own negation to a turn past it is 0 to 360, the whole ring, not 360 to 360, nobody).
    let face = ring_facing(o);
    let (start, end) = (wrap_angle(start + face), wrap_angle(end + face));
    let span = arc_length(start, end);
    let first = floor_to_place(start) as usize;
    let count = ceil_to_place(span) as usize;
    let mut found: Vec<u32> = Vec::new();
    for place in first..first + count {
        let body = ring.places[wrap_place_index(place as i32) as usize].body;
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
use crate::world::game::Data;
#[cfg(test)]
use model::build_if_never_built;
