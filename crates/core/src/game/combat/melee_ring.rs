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

use crate::math::{Quat, Vec2, Vec3};
use crate::world::objects::shapes::touches_edge;

use crate::game::combat::CreatureData;
use crate::game::combat::attack::reach::MELEE_REACH;
use crate::game::combat::hostile_to;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place as ObjectPlace;
use crate::world::state::object_table::ObjectId;
use bevy_ecs::entity::Entity;

/// `WithinBand` (`0x007A3090`, DAOLib dev/TURN_BASED.md, "Why an attacker with a ring offset is never in reach at its
/// place"): the flat distance between `a` and `b` (z ignored) lies from `least` less 0.05 (not below 0) to `most` plus
/// 0.05 (the double at `0x00AF70B0`).
///
/// The exe's arithmetic: the squared distance is summed on the x87 and stored as a float, its root stored as a float;
/// both bounds are taken against the double slack and compared unrounded, so they are kept in `f64` here (0.05 as a
/// float is a hair above the double, and a distance of exactly that float is out of a band of most 0). A NaN `least` is
/// kept, not clamped (the clamp is taken only where 0 is above it), so nothing is within it.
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
/// the goal (vector 1: the ring place as last chosen, [`crate::game::approach::Approach::melee_goal`]), with the
/// sub-action's float 2, never set by AttackStep so 0, as `most`.
pub fn on_place(here: Vec2, place: Vec2) -> bool {
    within_band(here, place, 0.0, 0.0)
}

use crate::TABLE_APPEARANCE;
use crate::game::combat::attack::line_of_sight;
use crate::game::combat::attack::reach;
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
/// What `MeleeRing::BuildPlaces` (0x007CB400) adds to the clamped radius (0x007CB41B `FADD double [0x00AE7D70]`): the
/// double 0.10000000149011612, the float 0.1 widened, so the sum stored as a float (0x007CB424) is the float sum.
const RADIUS_PAD: f32 = 0.1;
/// The bound `MeleeRingOffset` is clamped to, either way (`s_meleeRingOffsetLimit`, the float at `0x00C02204`;
/// `CreateMeleeRings` 0x006AC346..0x006AC393).
const MOST_OFFSET: f32 = 0.5;
/// The share of the clamped `MeleeRingOffset` ring 0 keeps as its offset (+0x24): the double at `0x00B0F500`,
/// multiplied at 0x006AC39E by `CreateMeleeRings` (the same double `SetupMovementPath` scales the personal space by,
/// [`crate::ai::movement::path_search::RADIUS_FACTOR`]).
pub(crate) const OFFSET_SHARE: f32 = 0.6;
/// Places each side of a claimed run that are marked as its margin: `MarkMargin` (0x007CB920) takes the larger of two
/// statics, both 1 (0x00C111D0, 0x00C111CC), and its loops run to it inclusive, so two places outward from each end.
const MARGIN: i32 = 2;

/// The least a ring's radius is before the 0.1 `BuildPlaces` adds (`MeleeRing::ClampRadius` 0x007CACE0, the float 1e-6
/// at 0x00B23120): a guard the table's rows never reach (`MeleeRing::ValidateCountIndex` 0x007CAD00 leaves the places'
/// count index at 0, the 40 of 0x00B230F8, whatever it held).
const MIN_RADIUS: f32 = 1e-6;
/// The squared distance from a ring's centre at or below which `MarkPerceivedBody` leaves a body's point where it is
/// (the float at 0x00B23120, compared at 0x007CC95E; [`Ring::mark_perceived_body`]).
const NEAR_CENTRE: f32 = 1e-6;

/// `MeleeRing::ClampRadius` (0x007CACE0): a radius below [`MIN_RADIUS`] is raised to it; one at or above it, or NaN
/// (the x87 compare's unordered result skips the store), is kept as it is.
fn clamp_radius(radius: f32) -> f32 {
    if radius < MIN_RADIUS { MIN_RADIUS } else { radius }
}

/// A ring's stored radius from its space: clamped (`ClampRadius`), then [`RADIUS_PAD`] added (`BuildPlaces` 0x007CB400,
/// 0x007CB40E..0x007CB424).
fn ring_radius(space: f32) -> f32 {
    clamp_radius(space + MELEE_REACH) + RADIUS_PAD
}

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

/// `CCCreature::CreateMeleeRings` (0x006AC2A0), from `BuildModel` (0x006BDC70, at 0x006BE1E6, for a changed appearance)
/// and `OnModelLoaded` (0x006C04C0, at 0x006C058E): every ring of `creature` destroyed, its claims, bodies and marks
/// with it (`MeleeRings::DestroyRings` 0x007CCC20 at 0x006AC2B4); ring 0 made from the appearance row, rings 1 to 9
/// from the meleering rows ([`build_rings`]), each read once here; then the centres made (CALL 0x006AC4F9). Its own
/// claims on others' rings stay. Nothing for an object that is not a creature.
pub fn create_melee_rings(world: &mut World, tables: &dyn Data, creature: u32) {
    if !crate::game::combat::is_creature(world, creature) {
        return;
    }
    let rings = build_rings(world, tables, creature);
    if let Some(r) = rings_of_mut(world, creature) {
        *r = MeleeRings { rings };
    }
    update_melee_ring_centre(world, creature);
}

/// The build for a creature never given its model (a fixture's), at an ask that can write its rings: see the module's
/// head. A test's alone: every creature in play is built at its load, and the exe builds none at an ask.
#[cfg(test)]
fn build_if_never_built(world: &mut World, tables: &dyn Data, creature: u32) {
    let never = world.creature(creature).is_some_and(|o| !o.melee_rings.built());
    if never {
        create_melee_rings(world, tables, creature);
    }
}

/// A bearing in degrees clockwise from +Y, in [0, 360), as `MeleeRing::PlaceOfPoint` (0x007CAF60) takes a point's: the
/// difference made unit by `Vector3::Normalized` (0x00451A30; so a point on the centre is (1, 0, 0), a bearing of 90),
/// its `Vector3::SignedAngleBetween` (0x004D4D10) with `Vector3::UnitY`, wrapped by `MeleeRing::WrapAngle` (0x007CAD20,
/// closed at 360, which no bearing reaches: [`place_of_point`]). `PointAtRingHeight` (0x007CAF30), which sets a point's
/// z to the ring's own before the angle is taken, is the 2D difference every caller here takes.
fn bearing(dx: f32, dy: f32) -> f32 {
    wrap_angle(Vec3::new(dx, dy, 0.0).normalized().signed_angle_between(Vec3::Y))
}

/// The unit direction of a ring's vertex at `angle` degrees clockwise from +Y: `MeleeRing::BuildPlaces` (0x007CB400)
/// turns `Vector3::UnitY` by `Quaternion::FromYawPitchRoll` of the angle negated, in degrees as the ring holds its step
/// (360 over the places, +0x14), through `Quaternion::RotateVector`.
fn vertex_direction(angle: f32) -> Vec2 {
    Quat::from_yaw_pitch_roll(-angle, 0.0, 0.0).rotate(Vec3::Y).xy()
}

/// The world-space vertex `index` of a ring at `centre` with `radius`.
fn ring_vertex(centre: Vec2, radius: f32, index: usize) -> Vec2 {
    centre + vertex_direction(index as f32 * STEP) * radius
}

/// `MeleeRing::PlaceMiddle` (0x007CB620): the middle of `place`'s chord, in the world. The place's two vertices
/// (`BuildPlaces` 0x007CB400: `place` and the next, the last place's second being vertex 0), each the unit direction
/// times the ring's stored `radius`, are each added to the ring's `centre` (`Math::Vector4f::Add` 0x00A38A20, CALL
/// 0x007CB650 and 0x007CB672), the two summed (`ADDPS` 0x007CB690) and the sum taken through `Vector3::DivideScalar` by
/// 2 (0x007CB699: times the reciprocal).
fn place_middle(centre: Vec3, radius: f32, place: usize) -> Vec3 {
    let vertex = |i: usize| ring_vertex(centre.xy(), radius, i).extend(centre.z);
    (vertex(place) + vertex((place + 1) % PLACES)).divide_scalar(2.0)
}

/// `MeleeRing::PlaceDirection` (0x007CB6B0): the unit direction from the ring's `centre` to a place's middle
/// ([`place_middle`] 0x007CB620, with the ring's stored `radius`), the difference (`SUBPS` 0x007CB6D9) made unit by
/// `Vector3::Normalized` (0x007CB6E2).
fn place_direction(centre: Vec3, radius: f32, place: usize) -> Vec2 {
    (place_middle(centre, radius, place) - centre).normalized().xy()
}

/// `MeleeRing::PlaceFacesAway` (0x007CB700): whether `place`'s direction ([`place_direction`] 0x007CB6B0, with the
/// ring's stored `radius`) points away from `point`: the point less the ring's `centre` (`SUBPS` 0x007CB72D) made unit
/// by `Vector3::Normalized` (0x007CB736; (1, 0, 0) within a millimetre of the centre), and the two's dot product below
/// 0. The products are summed on the x87 stack unrounded, y*y' and x*x' first (0x007CB73B to 0x007CB74E), then z*z'
/// (0x007CB750 to 0x007CB758; the decompile lists them in another order), and the sum stored as a float (0x007CB75A),
/// so it is kept in `f64` here: a negative sum stays negative where float products could round it to 0. The place's
/// direction has no z (its middle is at the centre's height, 0x007CB620), so its z product is a zero. The compare
/// (`TEST AH, 0x5` then `JP` at 0x007CB76D) is true on less only; a NaN is false.
fn place_faces_away(centre: Vec3, radius: f32, place: usize, point: Vec3) -> bool {
    let [px, py, pz] = place_direction(centre, radius, place)
        .extend(0.0)
        .to_array()
        .map(f64::from);
    let [tx, ty, tz] = (point - centre).normalized().to_array().map(f64::from);
    let dot = ((py * ty + px * tx) + pz * tz) as f32;
    dot < 0.0
}

/// Ring 0's row (`CreateMeleeRings` 0x006AC2A0): the creature's personal space and its appearance row's ring columns.
fn ring_data(world: &World, tables: &dyn Data, object: u32) -> RingData {
    let appearance = world.model_state(object).map_or(0, |o| o.appearance);
    let float = |column: &str| tables.m2da_float(TABLE_APPEARANCE, column, appearance, "");
    // `CreateMeleeRings` (0x006AC2A0) reads ring 0's columns into zeroed locals (0x006AC2D8..0x006AC2F4), so a missing
    // one is 0; the offset is clamped to the limit either way (0x006AC346..0x006AC393), then scaled (0x006AC39E) and
    // stored at +0x24.
    RingData {
        space: reach::per_space(world, tables, object),
        offset: float("MeleeRingOffset").unwrap_or(0.0).clamp(-MOST_OFFSET, MOST_OFFSET) * OFFSET_SHARE,
        start: float("MeleeRingDisabledStart").unwrap_or(0.0),
        end: float("MeleeRingDisabledEnd").unwrap_or(0.0),
        always: float("MeleeRingUpdateAlways").is_some_and(|v| v != 0.0),
        crust: 0,
    }
}

/// A creature's rings' rows, ring 0 first, as `CCCreature::CreateMeleeRings` (0x006AC2A0) reads them: rings 1 to 9 from
/// the tables 125 to 133 by the appearance row (0x006AC3F0..0x006AC4D8). A table the install lacks is skipped
/// (0x006AC409) and a row with no `CrustID` ends them (0x006AC42D). The `Radius`, the arc's two ends and
/// `MeleeRingUpdateAlways` are read into the same locals ring 0's personal space, ends and flag were read into, never
/// cleared between rings: a column a row lacks keeps the ring before's value (ring 0's personal space for the radius).
/// A ring 1 to 9's offset is the constructor's 0 (`MeleeRing::MeleeRing` 0x007CBF30; +0x24 is not written).
///
/// Left: ring N is `MeleeRings::At(N)` (0x006AC489), which would fill the index of a table skipped before a present one
/// with a ring never built (`MeleeRings::At` 0x007CCC30: no places, radius 0). The exe's own claim cannot walk such a
/// ring (`MeleeRing::Claim` 0x007CC2B0 tries a place before it tests the count, and a ring with none gives it the
/// static default place pointer at 0x00C35568), so the game's tables leave no gap before a present one (the dragons'
/// are `meleering1` on, crust nodes 40 to 43); here the rings are in the order their tables are found.
fn build_rings(world: &World, tables: &dyn Data, object: u32) -> Vec<Ring> {
    let first = ring_data(world, tables, object);
    let mut rows = [first; MOST_RINGS as usize + 1];
    let mut count = 1;
    let appearance = world.model_state(object).map_or(0, |o| o.appearance);
    let mut last = RingData { offset: 0.0, ..first };
    for n in 1..=MOST_RINGS {
        let table = TABLE_MELEERING + n;
        if tables.m2da_rows(table, "").is_none() {
            continue;
        }
        let Some(crust) = tables.m2da_int(table, "CrustID", appearance, "") else {
            break;
        };
        let float = |column: &str, kept: f32| tables.m2da_float(table, column, appearance, "").unwrap_or(kept);
        last = RingData {
            space: float("Radius", last.space),
            offset: 0.0,
            start: float("MeleeRingDisabledStart", last.start),
            end: float("MeleeRingDisabledEnd", last.end),
            always: tables
                .m2da_float(table, "MeleeRingUpdateAlways", appearance, "")
                .map_or(last.always, |v| v != 0.0),
            crust,
        };
        rows[count] = last;
        count += 1;
    }
    rows.into_iter().take(count).map(Ring::new).collect()
}

/// `CCCreature::UpdateMeleeRingCentre` (0x006A3060) over every ring of `creature`: each centre made again from where it
/// stands now, the ring's node (its first crust node of the row's `CrustID`, as the host last placed it) or else the
/// creature's position, plus the ring's offset (+0x24) times the orientation vector (+0x130) as it is, its z too
/// (0x006A3112..0x006A3142). The exe's callers: the client update (`RefreshIsInParty` 0x006BD4D0, CALL 0x006BD5F4,
/// after the throttle), the owner's refresh for a creature whose visible byte (+0x1AC) is clear (CALL 0x006AC54C) and
/// the build (CALL 0x006AC4F9). Nothing for a creature whose rings were never built, nor for an object that is no
/// creature.
pub fn update_melee_ring_centre(world: &mut World, creature: u32) {
    let Some(entity) = world.entity_of(creature) else {
        return;
    };
    let Ok(mut entity) = world.ecs_mut().get_entity_mut(entity) else {
        return;
    };
    let Ok((place, model, mut creature)) =
        entity.get_components_mut::<(&ObjectPlace, &ModelState, &mut CreatureData)>()
    else {
        return;
    };
    update_ring_centres(place, model, &mut creature);
}

/// Repositions a creature's melee rings from its place and current model pose.
pub fn update_ring_centres(place: &ObjectPlace, model: &ModelState, creature: &mut CreatureData) {
    let (position, orientation) = (place.position, place.orientation);
    let crust_nodes = &model.posed.crust_nodes;
    let melee_rings = &mut creature.melee_rings;
    for ring in &mut melee_rings.rings {
        let node = crust_nodes
            .iter()
            .find(|(id, _)| ring.row.crust != 0 && *id == ring.row.crust)
            .map(|(_, at)| *at);
        let Vec3 { x, y, z } = node.unwrap_or(position);
        let offset = ring.row.offset;
        ring.centre = Vec3::new(
            x + orientation.x * offset,
            y + orientation.y * offset,
            z + orientation.z * offset,
        );
    }
}

#[derive(Default, bevy_ecs::resource::Resource)]
struct RingScratch {
    shown: Vec<(u32, Entity)>,
    bodies: Vec<(u32, Vec3, f32)>,
}

/// The client update's part of the rings (`CCCreature::AIUpdate` 0x006BD4D0: every ring's centre, the loop 0x006BD5D2
/// to 0x006BD5F4 calling `UpdateMeleeRingCentre` 0x006A3060, after the movement (slot 0x110) and the corpse's decay,
/// before the cooldowns' tick): each object whose client update runs this frame ([`World::client_secs`]: on
/// `ClientAIMaster`'s list and past its throttle) has its rings' centres made again from where it stands now. A shown
/// creature's rings follow it only here, so a claim on them stands about the creature, not where its model was loaded.
pub fn update_melee_ring_centres_shown(world: &mut World, seconds: f32) {
    if world.client_update_held() {
        return;
    }
    let ecs = world.ecs_mut();
    let mut shown = std::mem::take(&mut ecs.get_resource_or_init::<RingScratch>().shown);
    shown.clear();
    ecs.resource_scope(
        |ecs, slice: bevy_ecs::change_detection::Mut<crate::ai::ai_slice::SliceState>| {
            let mut query = ecs.query::<(Entity, &ObjectId, &ObjectPlace, &ModelState, &mut CreatureData)>();
            shown.extend(query.iter(ecs).filter_map(|(entity, id, _, model, _)| {
                slice
                    .client_secs(id.0, model.scene.listed(), seconds)
                    .map(|_| (id.0, entity))
            }));
            shown.sort_unstable_by_key(|&(id, _)| id);
            for &(_, entity) in &shown {
                let (_, _, place, model, mut creature) = query.get_mut(ecs, entity).unwrap();
                update_ring_centres(place, model, &mut creature);
            }
        },
    );
    ecs.resource_mut::<RingScratch>().shown = shown;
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
    match t.kind {
        ObjectType::Creature => nearest_usable_ring(world, target, from).map_or(t_place.position, |(centre, _)| centre),
        ObjectType::Placeable => world
            .model_state(target)
            .map_or(t_place.position, |m| line_of_sight::placeable_strike_point(m, t_place)),
        _ => t_place.position,
    }
}

/// `MeleeRings::NearestUsableRing` (0x007CC1A0) as [`striking_point`] takes it: the centre and radius of the first of
/// `target`'s rings in the order of `|from - centre| - radius` (the sort `0x007CBCA0`, as the claim's) whose disabled
/// arc is under a whole turn (`MeleeRing::ArcLength` `0x007CAD50`, 0x007CC259..0x007CC269); none where no ring is
/// usable.
pub fn nearest_usable_ring(world: &World, target: u32, from: Vec3) -> Option<(Vec3, f32)> {
    rings_of(world, target)?
        .rings
        .iter()
        .filter(|ring| !ring.row.closes_ring())
        .map(|ring| (ring.distance_from(from), ring))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, ring)| (ring.centre, ring.radius))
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

/// A full turn in degrees, the `MeleeRing::WrapAngle` range's top (the 360 passed to `Angle::Wrap`, CALL 0x007CAD3D).
const FULL_TURN: f32 = 360.0;

/// `MeleeRing::FloorToPlace` (0x007CAE30): the place an angle in degrees falls in, `floor(degrees / 9)` (the ring's
/// degrees per place, +0x14), the quotient a float (0x007CAE3D), floored (`floor` 0x008E6110) and truncated to 64 bits
/// (0x007CAE6B), its low dword returned: 360 is place 40, left for the caller to wrap (`WrapPlaceIndex` 0x007CAFF0);
/// one not a number is the integer indefinite's low dword, 0, as the cast's own 0 is. Every caller (0x007CAFE4,
/// 0x007CB2A4, 0x007CC515) wraps the angle through `WrapAngle` first, so it is in [0, 360] or not a number: a count
/// past 64 bits, where `FISTP` stores the indefinite and the cast saturates, is not reached. The control word set to
/// truncate (0x007CAE55..0x007CAE67) and the float round trip (0x007CAE4D) change nothing of a floored float, a whole
/// number already.
fn floor_to_place(degrees: f32) -> u32 {
    (degrees / STEP).floor() as i64 as u32
}

/// `MeleeRing::WrapPlaceIndex` (0x007CAFF0): a place index brought into the ring's 40 (+0x4C, the count of its places).
/// A negative one has the count added once (0x007CAFFB), so -1 is 39 but -41 stays -1, out of range; one past the last
/// is taken modulo the count (`IDIV` 0x007CB008), so 40 is 0 and 85 is 5. Callers bounds-check what comes back
/// (0x007CB2BF), so a still-negative index names no place.
fn wrap_place_index(index: i32) -> i32 {
    let count = PLACES as i32;
    if index < 0 {
        index + count
    } else if index > count - 1 {
        index % count
    } else {
        index
    }
}

/// `MeleeRing::PlaceFree` (0x007CAED0): a place is free to `attacker` when it is not in the disabled arc (+8,
/// 0x007CAED4), not near-only (+9) unless `near_ok` (the claim's `dist < den`, the attacker inside the stand radius,
/// `MeleeRing::Claim` 0x007CC2B0), and each of its `holders` — the perceived body (+0xC), guard (+0x14), margin (+0x1C)
/// and claim (+0x18) — is nobody or the attacker itself.
fn place_free(disabled: bool, near: bool, holders: [u32; 4], attacker: u32, near_ok: bool) -> bool {
    !disabled && (!near || near_ok) && holders.iter().all(|&h| h == OBJECT_INVALID || h == attacker)
}

/// `MeleeRing::CeilToPlace` (0x007CAE80): the places an arc of `degrees` reaches into, `ceil(degrees / 9)` (the ring's
/// degrees per place, +0x14), the quotient a float (0x007CAE8D), ceiled (`ceil` 0x008E51D0) and stored to a float again
/// (0x007CAE9D, a whole number already, so unchanged), then truncated to 64 bits (`FISTP` under the control word set to
/// truncate, 0x007CAEA5..0x007CAEBB) and its low dword returned: a negative count is its two's complement, -1 is
/// 0xFFFFFFFF. A quotient not a number, or one past what 64 bits hold, is the integer indefinite (0x8000000000000000),
/// whose low dword is 0.
fn ceil_to_place(degrees: f32) -> u32 {
    /// 2^63, the first magnitude a 64-bit `FISTP` cannot hold.
    const TWO_POW_63: f32 = 9_223_372_036_854_775_808.0;
    let q = (degrees / STEP).ceil();
    if q.is_nan() || q >= TWO_POW_63 || q < -TWO_POW_63 {
        return 0;
    }
    q as i64 as u32
}

/// `MeleeRing::ArcLength` (0x007CAD50): the degrees clockwise from `start` to `end`. Where the end is below the start
/// (0x007CAD64..0x007CAD6B) it is `(360 - start) + end`, summed wider than a float and rounded to one once
/// (0x007CAD6D..0x007CAD75); else, equal ends, an end above, or either not a number (the unordered compare jumps too),
/// it is `end - start` as a float (0x007CAD60), so equal ends are no arc and 0 to 360 is a whole turn.
fn arc_length(start: f32, end: f32) -> f32 {
    if end < start {
        ((f64::from(FULL_TURN) - f64::from(start)) + f64::from(end)) as f32
    } else {
        end - start
    }
}

/// `MeleeRing::WrapAngle` (0x007CAD20) over `Angle::Wrap(v, 0, 360)` (CALL 0x007CAD3D): 360 is added while the angle is
/// below 0 and taken off while it is above 360, so the range is closed, [0, 360]: an angle of 360, or a positive
/// multiple of it, stays 360 (not 0), which makes a full arc of 360 degrees a span of 360. Each turn is added or taken
/// off as a float, one at a time, as `Angle::Wrap` stores it (0x004EDD93, 0x004EDDC8); an angle not a number is kept
/// (0x004EDD8B, 0x004EDDBB).
fn wrap_angle(angle: f32) -> f32 {
    crate::math::angle::wrap_degrees(angle, 0.0, FULL_TURN)
}

/// The bearing of a creature's facing (clockwise from +Y, like the places), from -180 to 180: `SignedAngleBetween`
/// (0x004D4D10) of its orientation vector (+0x130) and `Vector3::UnitY`, as `RefreshMeleeRing` (0x006AC510, the call at
/// 0x006AC5BF) hands it to `MarkDisabledArc` (0x007CB240) and `GetCreaturesInMeleeRing` (0x006712F0) adds it,
/// unwrapped. Its size is `AngleBetweenUnit` (0x004D4B80), acos of the 3-D dot not normalized, so acos(y): the yaw only
/// for a horizontal unit vector; a tilted or short one is another angle, and (0, 0, 0) is +90 (DAOLib
/// dev/TURN_BASED.md, "The angle's sign"). The places wrap the sum of it and an arc's end once (`WrapAngle`
/// 0x007CAD20); a facing wrapped to 0..360 first would round twice.
pub fn ring_facing(o: &ObjectPlace) -> f32 {
    o.orientation.signed_angle_between(Vec3::Y)
}

/// The stand radius `MeleeRing::Claim` (0x007CC2B0) works from: the ring's stored radius less 0.1 (`FSUB double
/// [0x00AE7D70]` at 0x007CC2FE, the double [`RADIUS_PAD`] widens to), plus the attacker's personal space, plus its ring
/// offset, summed on the x87 stack and stored as a float once (0x007CC313).
fn stand_radius(radius: f32, space: f32, offset: f32) -> f32 {
    ((f64::from(radius) - f64::from(RADIUS_PAD)) + f64::from(space) + f64::from(offset)) as f32
}

/// The places each side of the one under a creature of width `space` that its run takes on a ring whose stand radius is
/// `den` ([`stand_radius`]): the m of the run's 1 + 2m (`0x007CB9E0`). The run is free as a whole in `claim_in_ring`
/// (`MeleeRing::RunFree` `0x007CB010`: places c+k and c-k free for k up to half the run, with the place itself).
fn run_half(centre: Vec3, radius: f32, space: f32, den: f32) -> i32 {
    // The width `MeleeRing::Claim` passes (0x007CC317..0x007CC320): the ring's radius over the stored stand radius,
    // times the personal space, unrounded on the x87 stack and stored as a float.
    let width = (f64::from(radius) / f64::from(den) * f64::from(space)) as f32;
    // The run is 1 + 2m places (`uVar3 - 1 >> 1` of the claim's marking loop).
    (width_in_places(centre, radius, width) as i32 - RUN_CENTRE) / RUN_PER_COVERED
}

/// `MeleeRing::WidthInPlaces` (0x007CB9E0): a run of places, 1 + 2 per further place whose triangle a circle of `width`
/// about the ring's point on place 0 covers (`PlaceCoveredByCircle` 0x007CB790, called at 0x007CBA65,
/// [`place_covered_by_circle`]), from place 1 up to the first that it does not (0x007CBA6C) or the last (0x007CBA77).
/// The point is the ring's stored `radius` times `PlaceDirection` (0x007CB6B0) of place 0, each product rounded to a
/// float (0x007CBA2B to 0x007CBA3B), added to the ring's `centre` (`ADDPS` 0x007CBA44): the ring where it stands, not
/// at the origin.
fn width_in_places(centre: Vec3, radius: f32, width: f32) -> u32 {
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

/// `MeleeRing::PlaceCoveredByCircle` (0x007CB790): the circle of `width` about `point` meets an edge of the triangle of
/// the ring's centre and the place's two vertices, or the point lies in that triangle. The vertices are the ring's own
/// (`BuildPlaces` 0x007CB400: `place` and the next, the last place's second being vertex 0), each the unit direction
/// times the ring's stored `radius`, added to the `centre` (`Math::Vector4f::Add` 0x00A38A20, CALL 0x007CB7BC and
/// 0x007CB7DE). The edges are tried in turn, centre to the first vertex, the first to the second, the second back to
/// the centre (`Geometry::SegmentMeetsCircle` 0x004EB240, CALL 0x007CB7F4, 0x007CB81C and 0x007CB836,
/// [`touches_edge`]), then the triangle (`Geometry::PointInTriangle` 0x004EB070, CALL 0x007CB84E,
/// [`point_in_triangle`]).
fn place_covered_by_circle(centre: Vec2, radius: f32, place: usize, point: Vec2, width: f32) -> bool {
    let (e0, e1) = (
        ring_vertex(centre, radius, place),
        ring_vertex(centre, radius, (place + 1) % PLACES),
    );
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

/// `MeleeRingSpot` (`0x006A8EE0`, then the choice `0x007CC5B0`): the place on one of `target`'s rings for `attacker`,
/// in x and y, claimed when `claim` is set (letting go of its other places on this target first) or only found. `fits`
/// is the host's half of `MeleeRing::PointFits` (0x007CB0E0): the height of the walk grid's cell under a point
/// (`GetCellHeight` 0x00A473A0) where the grid's circle of the radius given about it is clear (`CircleClear`
/// 0x00A46FC0), none where it is not; the slope between the ring's centre and the point is tested here
/// ([`point_fits`]). The radius is always the attacker's own personal space. None where no ring has a run of places
/// free that fits: the approach's -5, `COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`. The tests' seam: play fits on the walk
/// grid ([`melee_place`]).
#[cfg(test)]
pub fn melee_ring_spot(
    world: &mut World,
    tables: &dyn Data,
    attacker: u32,
    target: u32,
    claim: bool,
    fits: &dyn Fn(Vec2, f32) -> Option<f32>,
) -> Option<Vec2> {
    melee_ring_place(world, tables, attacker, target, claim, RingFit::By(fits)).map(Vec3::xy)
}

/// Where a ring's place is fitted (`MeleeRing::PointFits` 0x007CB0E0's grid half): on the walk grid of the attacker's
/// area as it stands when the place is tried ([`ring_fits`]), or by the caller's own answer.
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

/// The place on one of `target`'s rings for `attacker`, with its height: `MeleeRing::StandPoint` (0x007CBA90) answers
/// the point `PointFits` passed, whose z it set to the ground cell's height (0x007CB10E), so the place stands on the
/// ground under it.
///
/// In order: `CCCreature::MeleeRingSpot` (0x006A8EE0) finds the attacker by `GetCreatureById` (0x005D58C0, the object's
/// type 6 only: an id naming no creature claims nothing, 0x006A8EFC) and takes its own personal space (slot 39, at
/// 0x006A8F47) and its own ring 0's offset; `MeleeRings::ClaimNearest` (0x007CC5B0) asked to claim first lets go of the
/// attacker's places on this target's rings (`MeleeRings::ReleaseClaim` 0x007CC060 at 0x007CC5E5; its places on another
/// target's rings stay until that command ends; a find alone ignores its own); the rings are tried nearest edge first
/// ([`MeleeRings::nearest_first`]), each by [`Ring::find_place`], and the first that gives a place is marked when
/// claiming ([`Ring::take`]).
pub fn melee_ring_place(
    world: &mut World,
    tables: &dyn Data,
    attacker: u32,
    target: u32,
    claim: bool,
    fits: RingFit<'_>,
) -> Option<Vec3> {
    world.get(attacker).filter(|a| a.kind == ObjectType::Creature)?;
    let at = world.place(attacker)?.position;
    #[cfg(test)]
    build_if_never_built(world, tables, target);
    #[cfg(test)]
    build_if_never_built(world, tables, attacker);
    let me = Attacker {
        id: attacker,
        at,
        space: reach::per_space(world, tables, attacker),
        offset: rings_of(world, attacker)
            .and_then(|r| r.rings.first())
            .map_or(0.0, |r| r.row.offset),
    };
    if claim && let Some(rings) = rings_of_mut(world, target) {
        rings.release(attacker);
    }
    let rings = rings_of(world, target)?;
    let fit = |p: Vec2| fits.fits(world, attacker, p, me.space);
    let (ring, found) = rings
        .nearest_first(at)
        .find_map(|i| rings.rings[i].find_place(&me, &fit).map(|found| (i, found)))?;
    if claim && let Some(rings) = rings_of_mut(world, target) {
        rings.rings[ring].take(&found, attacker);
    }
    Some(found.point)
}

/// `CCCreature::ReleaseMeleeRingClaim` (0x006A3610), from the shared end of every command (`Commands::EndShared`
/// 0x00746900 at 0x00746A65) with the command's object 0: `attacker`'s claims on `target`'s rings let go
/// (`MeleeRings::ReleaseClaim` 0x007CC060 on the target's +0xB44). A target that finds no creature (0x006A3628,
/// `GetCreatureById`) releases nothing. The only release a claim has: otherwise it ends by the same attacker's next
/// claim on the same target, by a body marked over it, or by the target's rebuild or destruction.
pub fn release_melee_ring_claim(world: &mut World, attacker: u32, target: u32) {
    if let Some(rings) = rings_of_mut(world, target) {
        rings.release(attacker);
    }
}

/// The attackers holding a claim on `target`'s ring `ring`, in the order they claimed (the list at +0x30); none for a
/// ring that does not exist.
pub fn claimants(world: &World, target: u32, ring: usize) -> Vec<u32> {
    rings_of(world, target)
        .and_then(|r| r.rings.get(ring))
        .map_or_else(Vec::new, |r| r.claimants.clone())
}

/// The share of the span from the attacker to the stand radius that `MeleeRing::StandPoint` steps inward by
/// (`s_standPointStepFraction`, the float at `0x00C111D4`, 0x007CBB3C; DAOLib dev/TURN_BASED.md, "Melee ring: bodies,
/// the stand point's retry").
const STAND_POINT_STEP_FRACTION: f32 = 0.1;
/// The least step `MeleeRing::StandPoint` takes inward (`s_standPointMinStep`, the float at `0x00C111D8`, 0x007CBB44),
/// a floor on [`STAND_POINT_STEP_FRACTION`]'s share.
const STAND_POINT_MIN_STEP: f32 = 0.01;

/// `MeleeRing::StandPoint` (0x007CBA90): the point a place of the ring is stood on. It tries the point at `far` along
/// place `place`'s direction from the centre ([`place_direction`], `MeleeRing::PlaceDirection` 0x007CB6B0) with
/// [`point_fits`]; where that does not fit and `near_ok` is set, it steps inward by max([`STAND_POINT_STEP_FRACTION`] *
/// (far - near), [`STAND_POINT_MIN_STEP`]) from far - step, trying each radius while it is over `near` (0x007CBB73 and
/// 0x007CBBD6, `TEST AH, 0x41`: r <= near stops). Answers the first point that fits.
fn stand_point(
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

/// `MeleeRing::PointFits` (0x007CB0E0) of a point on the ring whose centre is `centre`: the point takes the height of
/// the walk grid's cell under it (`GetCellHeight`, CALL 0x007CB103, stored at 0x007CB10E); it fits where the elevation
/// of `Vector3::Normalized` of the point less the centre (0x004EE5A0, CALL 0x007CB12D) is at most 60 degrees in size
/// (0x007CB13F against the double at 0x00B03BF8, `TEST AH, 0x41` at 0x007CB147) and the grid's circle about it is clear
/// (`CircleClear`, CALL 0x007CB15E). `fits` is the host's cell height where the circle is clear. Answers the point with
/// that height.
fn point_fits(centre: Vec3, p: Vec2, fits: &dyn Fn(Vec2) -> Option<f32>) -> Option<Vec3> {
    let z = fits(p)?;
    let Vec3 { x: cx, y: cy, z: cz } = centre;
    // `Vector3::Normalized` (0x00451A30) gives (1, 0, 0), level, for a vector within a millimetre.
    let slope = Vec3::new(p.x - cx, p.y - cy, z - cz).normalized().elevation();
    (slope.abs() <= SLOPE_DEGREES).then_some(Vec3::new(p.x, p.y, z))
}

/// `Geometry::PointInTriangle` (0x004EB070), in x and y: `u.cross(v) = u.x v.y - u.y v.x` and the point is in when
/// `(p - a).cross(b - a)`, `(p - b).cross(c - b)` and `(p - c).cross(a - c)` are all at least 0 (the edges count as
/// inside; only one winding can hold a point). The ring's places run clockwise from +Y, so centre, vertex, next vertex
/// is the winding that does. Only a product below 0 is outside: a product that is not a number passes each test
/// (0x004EB0A3 `TEST AH, 0x41` and 0x004EB0D1, 0x004EB0F4 `JNP` all take unordered as at least 0). The products stay on
/// the x87 stack unrounded: f64 here. Also `WalkGrid::triangle_clear`'s test (`Pathfinding::Grid::TriangleClear`
/// 0x00A471E0, 0x00A47353).
pub fn point_in_triangle(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let d = |x: f32, y: f32| f64::from(x) - f64::from(y);
    let cross = |o: Vec2, u: Vec2, v: Vec2| d(p.x, o.x) * d(v.y, u.y) - d(v.x, u.x) * d(p.y, o.y);
    let holds = |x: f64| x >= 0.0 || x.is_nan();
    holds(cross(a, a, b)) && holds(cross(b, b, c)) && holds(cross(c, c, a))
}

/// `MeleeRing::PlaceOfPoint` (0x007CAF60): the place under a point's [`bearing`] from the ring's centre, the point at
/// the ring's height (every caller levels it first, `PointAtRingHeight` 0x007CAF30), floored to its place
/// (`FloorToPlace` 0x007CAE30). `WrapAngle` is closed at 360, but no bearing gets there: the least angle below 0 that
/// `SignedAngleBetween` gives is acos of the float under 1, about -0.02 degrees, and 360 added to it is a float under
/// 360; so the place is one of the 40. Where the attacker's place starts a claim (`Claim` 0x007CC2B0) and a body's run
/// starts (0x007CC870, 0x007CC730).
fn place_of_point(centre: Vec2, at: Vec2) -> u32 {
    floor_to_place(bearing(at.x - centre.x, at.y - centre.y))
}

/// The places a body at `point` covers (`MeleeRing::PlacesCoveredBy` `0x007CC730`), `point` as `MarkPerceivedBody`
/// (0x007CC870, [`Ring::mark_perceived_body`]) hands it, already put on the radius where it lay inside: none unless the
/// point is, in x and y, within the ring's stored radius plus `width` (its PersonalSpace) of the ring's centre, the
/// bound included (`0x004EB340`); else the place under its bearing and the ones up and down from it, each way until a
/// place is turned away by `0x007CB700` (normalize(the place's middle, `0x007CB620`: the mean of its two vertices)
/// against normalize(the point less the ring's centre): a negative dot product) or by `0x007CB790` (not covered: the
/// body's circle, `width` about the point, meets none of the edges of the triangle of the ring's centre and the place's
/// two vertices, `0x004EB240`: an end strictly inside the circle or the nearest point within the segment at most
/// `width` away, and the point is not inside that triangle, `point_in_triangle`). Each way also stops at a near-only
/// place (+9); the place under the bearing is taken whatever it is. The walk has no cap: with every place covered it
/// lists up to 2n - 1 places, repeats and all. The places in the walk's order: the place under the bearing, the up run,
/// then the down run.
fn body_places(
    centre: Vec2,
    radius: f32,
    point: Vec2,
    width: f32,
    near: &[bool; PLACES],
    mut mark: impl FnMut(usize),
) -> i32 {
    // `PlacesCoveredBy` tests the point it is given (0x007CC74A), the one `MarkPerceivedBody` has put on the radius or
    // left where it stands (0x007CC9F5), against the ring's stored radius plus the body's width (0x004EB340).
    if !point.within_radius(width, centre, radius) {
        return 0;
    }
    // `PlaceOfPoint` (0x007CAF60) of the point the walk is given.
    let c = place_of_point(centre, point) as i32;
    let n = PLACES as i32;
    // `PlaceFacesAway` (0x007CB700) of the point at the ring's height, then `PlaceCoveredBy` (0x007CB790).
    let turned_away = |p| {
        place_faces_away(centre.extend(0.0), radius, p, point.extend(0.0))
            || !place_covered_by_circle(centre, radius, p, point, width)
    };
    // The place under the bearing, then the up run, then the down run, each appended (`push_back` 0x007CC7B3 and
    // 0x007CC851). `WrapPlaceIndex` (0x007CAFF0): c is in [0, 40], so c ± k (k < 40) is within one wrap of the ring.
    mark(wrap_place_index(c) as usize);
    let mut count = 1;
    for dir in [1, -1] {
        for k in 1..n {
            let p = wrap_place_index(c + dir * k) as usize;
            if near[p] || turned_away(p) {
                break;
            }
            mark(p);
            count += 1;
        }
    }
    count
}

/// The host's walk grid as `RefreshMeleeRing` (`0x006AC510`) asks it for a ring's walls: `ring_clear(centre, radius)`
/// is `0x00A46FC0(area, centre, radius, 0, 0)` (no cell of kind 7 or 8 and up about the centre: the whole ring is
/// open), and `wedge_clear([centre, v_i, v_i+1])` is `0x00A471E0` (no such cell's middle in the place's triangle, by
/// `Geometry::PointInTriangle` `0x004EB070`). Both answer false where the area has no walk grid or one of no cells
/// (0x00A46FE0, 0x00A4720E), so every place the arc leaves open is near-only there. `cell_height(at)` is
/// `Pathfinding::World::GetCellHeight` (`0x00A473A0`: the height of the walk grid's cell the point is in, by
/// `RowOfPoint`, `ColumnOfPoint` and `CellHeight`), 0 where the level has no walk grid or the point is off it
/// (0x00A473EA `FLDZ`, `CellHeight` 0x00A49316), as the exe has it: the slope pass then reads a ring above z 0 against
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
    /// No walls anywhere and every cell's height 0 (`GetCellHeight` with no walk grid, 0x00A473EA): no place is
    /// near-only for a ring at z 0.
    pub fn open() -> Self {
        Self {
            ring_clear: &open_ring,
            wedge_clear: &open_wedge,
            cell_height: &no_height,
        }
    }
}

/// The melee ring's slope limit: a place whose middle is more than this many degrees above or below the ring's centre
/// is near-only (`RefreshMeleeRing`, the double at 0x00B03BF8, compared at 0x006AC892: `|Elevation| > 60`), and a stand
/// point that steep does not fit (`MeleeRing::PointFits`, the same double compared at 0x007CB13F).
const SLOPE_DEGREES: f32 = 60.0;

/// The near-only marks of one ring in use (`RefreshMeleeRing` `0x006AC510`, after the disabled arc `0x007CB240`): where
/// the whole ring is clear (`0x00A46FC0` with the ring's stored radius, flags 0 and 0) every mark goes
/// (`MeleeRing::ClearNearOnly` `0x007CB1A0`); else each place the arc leaves open is near-only exactly when a wall
/// cell's middle lies in its triangle (`0x00A471E0` over the centre and the place's two vertices, centre + (sin 9i, cos
/// 9i) * radius), a disabled place keeping its old mark. Then, either way, the slope pass (0x006AC7C7-0x006AC8BD): each
/// place neither disabled (+8, 0x006AC7DC) nor near-only (+9, 0x006AC7F8) takes its middle (`MeleeRing::PlaceMiddle`
/// 0x007CB620, halfway between its two vertices) at the walk grid's cell height there (0x006AC846,
/// [`RingWalls::cell_height`]) and is near-only when that point is more than 60 degrees above or below the ring's
/// centre (0x006AC880 `Vector3::Elevation` of the normalised difference, 0x006AC89D; the mark 0x006AC8B2).
fn mark_near(ring: &mut Ring, walls: &RingWalls<'_>) {
    let (centre3, radius) = (ring.centre, ring.radius);
    let centre = centre3.xy();
    if (walls.ring_clear)(centre, radius) {
        for place in &mut ring.places {
            place.near_only = false;
        }
    } else {
        for (p, place) in ring.places.iter_mut().enumerate() {
            if !place.disabled {
                place.near_only = !(walls.wedge_clear)([
                    centre,
                    ring_vertex(centre, radius, p),
                    ring_vertex(centre, radius, (p + 1) % PLACES),
                ]);
            }
        }
    }
    for (p, place) in ring.places.iter_mut().enumerate() {
        if place.disabled || place.near_only {
            continue;
        }
        let middle = place_middle(centre3, radius, p);
        let z = (walls.cell_height)(middle.xy());
        let Vec3 { x: cx, y: cy, z: cz } = centre3;
        // `Vector3::Elevation` (0x004EE5A0) of the direction as `Vector3::Normalized` gives it (0x00451A30).
        let d = Vec3::new(middle.x - cx, middle.y - cy, z - cz);
        if d.normalized().elevation().abs() > SLOPE_DEGREES {
            place.near_only = true;
        }
    }
}

/// `CCCreature::RefreshMeleeRing` (`0x006AC510`), the owner's own, from `CCCreature::Update` (0x006BE83B, the loop on
/// +0xB48..+0xB4C) in the statue block, so an owner whose update does not run this frame (its turn in the time slice,
/// `World_Update` 0x0064B010; a statue, a non-combatant, one in no AI level list) keeps its rings as they were. In
/// order:
/// 1. the centres made again for a creature whose visible byte (+0x1AC) is clear (0x006AC51F, CALL 0x006AC54C): a shown
///    one's are the client update's (CALL 0x006BD5F4), made before the updates;
/// 2. a ring with no claimant (0x006AC579) that is not update-always (0x006AC583) is emptied (`MeleeRing::Clear`
///    0x007CBDD0), bodies, marks and disabled arc and all;
/// 3. any other has its disabled arc marked from the owner's facing now ([`Ring::mark_disabled_arc`]), then its
///    near-only places ([`mark_near`], the walls `walls` gives), then the bodies (`MeleeRing::MarkPerceivedBody`
///    `0x007CC870`) of the creatures its owner perceives, every id of its set that is a creature, in ascending id up to
///    the owner's own.
pub fn refresh_melee_ring(world: &mut World, tables: &dyn Data, owner: u32, walls: Walls<'_>) {
    #[cfg(test)]
    build_if_never_built(world, tables, owner);
    if world.model_state(owner).is_some_and(|o| !o.scene.shown()) {
        update_melee_ring_centre(world, owner); // CALL 0x006AC54C
    }
    let Some(mut rings) = rings_of_mut(world, owner).map(std::mem::take) else {
        return;
    };
    let in_use = |r: &Ring| !r.unclaimed() || r.row.always;
    let face = world.place(owner).map_or(0.0, ring_facing);
    let mut bodies = std::mem::take(&mut world.ecs_mut().get_resource_or_init::<RingScratch>().bodies);
    bodies.clear();
    bodies.extend(perceived_bodies(world, tables, owner));
    let area = world.place(owner).map(|o| o.area);
    // The owner's area's grid (`AreaGridMap::Find` 0x00A486A0 in 0x00A46FC0, 0x00A471E0 and 0x00A473A0), as it stands
    // now.
    let grid = area.and_then(|a| world.area_grids().get(a));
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
    for ring in &mut rings.rings {
        if !in_use(ring) {
            ring.clear();
            continue;
        }
        ring.mark_disabled_arc(face);
        mark_near(ring, walls);
        for &(who, at, space) in &bodies {
            ring.mark_perceived_body(who, at, space);
        }
    }
    world.ecs_mut().resource_mut::<RingScratch>().bodies = bodies;
    if let Some(r) = rings_of_mut(world, owner) {
        *r = rings;
    }
}

/// The bodies a refresh marks: the owner's perceived set (+0xC18, a `std::set`) walked in ascending id (0x006AC8F8 the
/// first, 0x006AC971 the next), each id that resolves to a creature (0x006AC91E, `GetCreatureById`) with its place and
/// PersonalSpace (slot 0x9C). The walk stops at the owner's own id (0x006AC908 `CMP ESI, EAX; JZ` out of the loop): an
/// id after it is not marked. The order is seen: a body marked earlier keeps a place against a later one at the same
/// distance, and keeps a guard mark the later one would have made.
fn perceived_bodies<'a>(
    world: &'a World,
    tables: &'a dyn Data,
    owner: u32,
) -> impl Iterator<Item = (u32, Vec3, f32)> + 'a {
    world
        .creature(owner)
        .into_iter()
        .flat_map(|creature| creature.perception.perceived())
        .take_while(move |&who| who != owner)
        .filter_map(|who| {
            world.get(who).filter(|o| o.kind == ObjectType::Creature)?;
            Some((who, world.place(who)?.position, reach::per_space(world, tables, who)))
        })
}

/// `MeleeRings::ClearBody` (0x007CBC50): `who` taken off every ring of `owner`, as `UpdatePerception` (0x006B89B0, at
/// 0x006B8BF6) does for each creature it loses: until then a body keeps the places it was last marked on.
pub(crate) fn clear_body(world: &mut World, owner: u32, who: u32) {
    if let Some(rings) = rings_of_mut(world, owner) {
        rings.clear_body(who);
    }
}

/// Whether a place of a ring fits on the walk grid, and the height there: its circle of `space` free (the circle test
/// 0x00A46FC0 from `MeleeRing::StandPoint` 0x007CBA90), the height the cell's. None where the area has no walk grid:
/// the circle test answers 0 for an area with none (0x00A46FE0).
fn ring_fits(grid: Option<&crate::ai::pathfinding::grid::WalkGrid>, at: Vec2, space: f32) -> Option<f32> {
    let g = grid?;
    g.is_free_with(at, space, true, false).then(|| g.cell_height(at))
}

/// `CCCreature::MeleeRingSpot`'s (0x006A8EE0) way with the walk grid: `claim` run with the attacker's own creature
/// stamp lifted from its area's grid where it has one (0x006A8F25, `MovementPath::LiftObstacle` 0x00A627D0 at
/// 0x006A8F30) and put back after it (0x006A8F7D, `PlaceObstacle` 0x006A3BC0), so the attacker's own body does not make
/// the places about it unfit; as it is where the area has no grid.
pub fn with_own_stamp_lifted<T>(world: &mut World, attacker: u32, claim: impl FnOnce(&mut World) -> T) -> T {
    let lifted = world.walk_grid_of_mut(attacker).and_then(|g| {
        let stamp = g.creature_stamp(attacker).copied()?;
        g.lift_creature(attacker);
        Some(stamp)
    });
    let out = claim(world);
    if let Some(stamp) = lifted
        && let Some(g) = world.walk_grid_of_mut(attacker)
    {
        g.place_creature(attacker, stamp);
    }
    out
}

/// The attacker's place on the target's melee ring, asked and claimed (`MeleeRingSpot` 0x006A8EE0, its own stamp
/// lifted), each place fitted to its area's walk grid with the attacker's own personal space: the space the melee
/// approach hands the query (its float 3, read at 0x007AA5FD) is never read. None where the ring has no room.
pub fn melee_place(world: &mut World, tables: &dyn Data, attacker: u32, target: u32) -> Option<Vec2> {
    with_own_stamp_lifted(world, attacker, |world| {
        melee_ring_place(world, tables, attacker, target, true, RingFit::WalkGrid).map(Vec3::xy)
    })
}

/// [`refresh_melee_ring`] for every creature whose rings are built, by id, where its update reaches the statue block:
/// what a test of the rings runs in place of the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn refresh_bodies(f: &mut crate::scripting::commands::Functions<'_>, walls: &RingWalls<'_>) {
    let ecs = f.game.world.ecs_mut();
    let mut query = ecs.query::<(&ObjectId, &CreatureData)>();
    let mut owners: Vec<u32> = query
        .iter(ecs)
        .filter(|(_, creature)| creature.melee_rings.built())
        .map(|(id, _)| id.0)
        .collect();
    owners.sort_unstable();
    for owner in owners {
        if crate::frame::turn_of(f.game.world, owner).is_some_and(|t| t.statue_block) {
            crate::game::combat::melee_ring::refresh_melee_ring(
                f.game.world,
                f.game.tables(),
                owner,
                Walls::Given(walls),
            );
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

/// The approach's standing counter (the sub-action's integer 1 and flag 8; `0x007A9130`, DAOLib dev/TURN_BASED.md).
/// Each update compares the place the controller gave it with the place the update before gave (vector 2, set after
/// every walk part, 0x007A9530): a step of 2 cm or more (`DistanceSquaredXY` 0.0004) arms the count (flag 8) and zeroes
/// it; a shorter one, with the count armed and the creature's AI level (`[+0x2B0]`) above 1, adds the creature's own
/// milliseconds if the update was under 300 ms, and past 1,000 ms times 1 (the combat data's first dword,
/// `[creature+0xC60]`, and the byte +0xCFC, `CCCreature::UpdateByte0xCFC` 0x006A42E0, both non-zero: `quick`, the
/// host's `fighting`) or times 2 (0x007A9812-0x007A9830) it fails the command with -4. There is no memory of where the
/// walker last moved: each update's own step is the test, so a walker pinned in place with a jitter under 2 cm a step
/// stands, and one that creeps over 2 cm a step does not. A search made with the goal chosen (flag 3), not a re-path
/// (state 2), zeroes the count and arms it (`restart`, 0x007A9250); a search by the path's end alone (flag 4, or no
/// path yet) does neither.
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

    /// The search answered 4 (still searching): the update keeps the creature's place as the next walk part's to
    /// compare with (`SetVector(2, position)` at 0x007A9460) and returns before the walk part, counting nothing.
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
pub fn in_melee_reach(world: &World, tables: &dyn Data, attacker: u32, target: u32, place: Vec2) -> bool {
    let (Some(a), Some(t)) = (world.place(attacker), world.place(target)) else {
        return false;
    };
    let (a, t) = (a.position, t.position);
    let centres = a.distance(t);
    centres <= reach::reach(world, tables, attacker, target) && within_band(a.xy(), place, MELEE_REACH, 0.0)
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
