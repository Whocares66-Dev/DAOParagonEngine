//! Melee ring fixture tables and geometry and occupancy probes.

use super::{
    Functions, MELEE_REACH, ObjectType, RingFit, RingWalls, Vec2, Vec3, Walls, World, built_ring_centre, claimants,
    creatures_in_ring, melee_ring_place, melee_ring_spot, nearest_usable_ring, refresh_melee_ring,
};

/// The degrees of one place: 360 over the ring's 40 places (`MeleeRing::BuildPlaces` 0x007CB427..0x007CB451).
pub(crate) const STEP: f32 = 9.0;
/// The places of a ring (the table at 0x00B230F8).
pub(crate) const PLACES: usize = 40;
/// What `BuildPlaces` adds to a ring's clamped radius (0x007CB41B) and `MeleeRing::Claim` takes off for the stand
/// distance (0x007CC2FE).
pub(crate) const PAD: f32 = 0.1;
/// The share of `MeleeRingOffset` ring 0 keeps as its offset (0x00B0F500, multiplied at 0x006AC39E).
pub(crate) const OFFSET_SHARE: f32 = 0.6;
/// The bound `MeleeRingOffset` is held to either way (the float at 0x00C02204).
pub(crate) const MOST_OFFSET: f32 = 0.5;
/// How far a probe stands from the ring's centre: outside every stand distance here.
pub(crate) const RING_FAR: f32 = 5.0;
/// How close two points must be to be one: the arithmetic is the exe's in floats, the answers to a tenth of a
/// millimetre.
pub(crate) const RING_CLOSE: f32 = 1e-4;

/// Appearance rows of the fixtures' install (table 2, apr_base); every row has a `PerSpace` of [`HUMAN_SPACE`] unless
/// it says otherwise.
pub(crate) const HUMAN: i32 = 0;
/// `PerSpace` [`WIDE_SPACE`].
pub(crate) const WIDE: i32 = 1;
/// `PerSpace` [`NARROW_SPACE`]: a run and a body of one place on a human's ring.
pub(crate) const NARROW: i32 = 2;
/// `MeleeRingOffset` [`OFFSET`].
pub(crate) const OFFSET_ROW: i32 = 3;
/// `MeleeRingOffset` [`PAST_LIMIT`], and its negation.
pub(crate) const FAR_FORWARD: i32 = 4;
pub(crate) const FAR_BACK: i32 = 5;
/// Ring 0 disabled 0 to 360: closed all round.
pub(crate) const CLOSED: i32 = 6;
/// `MeleeRingUpdateAlways` set, no arc.
pub(crate) const ALWAYS: i32 = 7;
/// Update-always rings disabled from -45 to 45, 0 to 18, 0 to 18.5, 350 to 10, and 369 to 0.
pub(crate) const ARC: i32 = 8;
pub(crate) const ARC_18: i32 = 9;
pub(crate) const ARC_18_5: i32 = 10;
pub(crate) const WRAP_10: i32 = 11;
pub(crate) const PAST_TURN: i32 = 12;
/// A broodmother's ring 0: `PerSpace` [`BROOD_SPACE`], disabled 75 to -67, update-always.
pub(crate) const BROOD: i32 = 13;
/// A dragon's: ring 0 of `PerSpace` 0.5 closed all round with an offset past the limit; `meleering1` on node [`LEFT`]
/// (`Radius` [`LEFT_RADIUS`]), `meleering2` on node [`RIGHT`] (`Radius` [`RIGHT_RADIUS`]), `meleering3` without the
/// row, `meleering4` on node [`NEVER`].
pub(crate) const HANDS: i32 = 14;
/// Ring 0 of `PerSpace` 0.5 disabled 90 to 180 and update-always; `meleering1` on [`LEFT`] with no column of its own,
/// `meleering2` on [`RIGHT`] with `Radius` [`SPARSE_RADIUS`] alone.
pub(crate) const SPARSE: i32 = 15;
/// Ring 0 of `PerSpace` 0.5, `meleering1` on [`LEFT`] of `Radius` 0.5: two rings of one radius, open.
pub(crate) const TWO: i32 = 16;
/// [`TWO`] with ring 1 disabled 0 to 360.
pub(crate) const TWO_CLOSED_1: i32 = 17;
/// Ring 0 of `PerSpace` 0.5, `meleering1` on [`LEFT`] of `Radius` 3.0, `meleering2` on [`RIGHT`] of `Radius` 0.5.
pub(crate) const EDGE: i32 = 18;
/// Ring 0 of `PerSpace` 0.5 disabled 0 to 360, 0 to 350, 350 to 340, or from an end not a number to 360; each with
/// `meleering1` on [`LEFT`] of `Radius` 0.5, open.
pub(crate) const CLOSED_R1: i32 = 19;
pub(crate) const ALMOST_R1: i32 = 20;
pub(crate) const WRAPPED_R1: i32 = 21;
pub(crate) const NAN_R1: i32 = 22;

pub(crate) const HUMAN_SPACE: f32 = 0.35;
pub(crate) const WIDE_SPACE: f32 = 1.0;
pub(crate) const NARROW_SPACE: f32 = 0.01;
/// [`TWO`]'s, [`HANDS`]', [`SPARSE`]'s and [`EDGE`]'s ring 0 `PerSpace`.
pub(crate) const HALF_SPACE: f32 = 0.5;
pub(crate) const BROOD_SPACE: f32 = 1.8;
pub(crate) const OFFSET: f32 = 0.3;
pub(crate) const PAST_LIMIT: f32 = 2.0;
pub(crate) const LEFT_RADIUS: f32 = 0.3;
pub(crate) const RIGHT_RADIUS: f32 = 0.5;
pub(crate) const SPARSE_RADIUS: f32 = 0.2;
pub(crate) const EDGE_RADIUS: f32 = 3.0;
/// The crust node ids the meleering rows name.
pub(crate) const LEFT: i32 = 40;
pub(crate) const RIGHT: i32 = 41;
pub(crate) const NEVER: i32 = 42;

/// The tables a ring is read from: apr_base (2) and `meleering1` to `meleering9` (125 to 133).
pub(crate) const APPEARANCE: i32 = crate::TABLE_APPEARANCE;
pub(crate) const MELEERING_1: i32 = 125;
pub(crate) const MELEERING_2: i32 = 126;
pub(crate) const MELEERING_3: i32 = 127;
pub(crate) const MELEERING_4: i32 = 128;

/// The fixtures' install: the appearance rows above and their meleering rows.
pub(crate) struct Book;

impl crate::world::game::Data for Book {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if column != "CrustID" {
            return None;
        }
        match (table, row) {
            (MELEERING_1, HANDS | SPARSE | TWO | TWO_CLOSED_1 | EDGE | CLOSED_R1 | ALMOST_R1 | WRAPPED_R1 | NAN_R1) => {
                Some(LEFT)
            }
            (MELEERING_2, HANDS | SPARSE | EDGE) => Some(RIGHT),
            (MELEERING_4, HANDS) => Some(NEVER),
            _ => None,
        }
    }

    fn m2da_bool(&self, table: i32, column: &str, row: i32) -> Option<bool> {
        if column != "MeleeRingUpdateAlways" {
            return None;
        }
        match (table, row) {
            (APPEARANCE, ALWAYS | ARC | ARC_18 | ARC_18_5 | WRAP_10 | PAST_TURN | BROOD | SPARSE) => Some(true),
            (MELEERING_1 | MELEERING_2, HANDS) => Some(false),
            _ => None,
        }
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        let arc = |start: f32, end: f32| match column {
            "MeleeRingDisabledStart" => Some(start),
            "MeleeRingDisabledEnd" => Some(end),
            _ => None,
        };
        if table == APPEARANCE {
            let space = match row {
                WIDE => WIDE_SPACE,
                NARROW => NARROW_SPACE,
                BROOD => BROOD_SPACE,
                HANDS | SPARSE | TWO | TWO_CLOSED_1 | EDGE | CLOSED_R1 | ALMOST_R1 | WRAPPED_R1 | NAN_R1 => HALF_SPACE,
                _ => HUMAN_SPACE,
            };
            if column == "PerSpace" {
                return Some(space);
            }
            if column == "MeleeRingOffset" {
                return match row {
                    OFFSET_ROW => Some(OFFSET),
                    FAR_FORWARD | HANDS => Some(PAST_LIMIT),
                    FAR_BACK => Some(-PAST_LIMIT),
                    _ => None,
                };
            }
            return match row {
                CLOSED | HANDS | CLOSED_R1 => arc(0.0, 360.0),
                ARC => arc(-45.0, 45.0),
                ARC_18 => arc(0.0, 18.0),
                ARC_18_5 => arc(0.0, 18.5),
                WRAP_10 => arc(350.0, 10.0),
                PAST_TURN => arc(369.0, 0.0),
                BROOD => arc(75.0, -67.0),
                SPARSE => arc(90.0, 180.0),
                ALMOST_R1 => arc(0.0, 350.0),
                WRAPPED_R1 => arc(350.0, 340.0),
                NAN_R1 => arc(f32::NAN, 360.0),
                _ => None,
            };
        }
        let radius = column == "Radius";
        match (table, row) {
            (MELEERING_1, HANDS) if radius => Some(LEFT_RADIUS),
            (MELEERING_2, HANDS) if radius => Some(RIGHT_RADIUS),
            (MELEERING_1 | MELEERING_2, HANDS) => arc(0.0, 0.0),
            (MELEERING_2, SPARSE) if radius => Some(SPARSE_RADIUS),
            (MELEERING_1, TWO | CLOSED_R1 | ALMOST_R1 | WRAPPED_R1 | NAN_R1) if radius => Some(HALF_SPACE),
            (MELEERING_1, TWO | CLOSED_R1 | ALMOST_R1 | WRAPPED_R1 | NAN_R1) => arc(0.0, 0.0),
            (MELEERING_1, TWO_CLOSED_1) if radius => Some(HALF_SPACE),
            (MELEERING_1, TWO_CLOSED_1) => arc(0.0, 360.0),
            (MELEERING_1, EDGE) if radius => Some(EDGE_RADIUS),
            (MELEERING_2, EDGE) if radius => Some(RIGHT_RADIUS),
            _ => None,
        }
    }

    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        // `meleering3` has no row for any appearance; `meleering5` to `meleering9` are not in the install.
        matches!(table, MELEERING_1 | MELEERING_2 | MELEERING_3 | MELEERING_4).then_some(1)
    }
}

/// A ring's radius for a space: the space, the reach and the pad (`CreateMeleeRings` 0x006AC3B0, `BuildPlaces`
/// 0x007CB400).
pub(crate) fn radius(space: f32) -> f32 {
    space + MELEE_REACH + PAD
}

/// Where an attacker of `space` and ring offset `offset` stands from the centre of a ring of `radius`
/// (`MeleeRing::Claim` 0x007CC2FB..0x007CC313).
pub(crate) fn stand(radius: f32, space: f32, offset: f32) -> f32 {
    radius - PAD + space + offset
}

/// Functions over `world` with the fixtures' install.
pub(crate) fn with_book(world: &mut World) -> Functions<'_> {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = &Book;
    f
}

/// A creature of appearance `row` at `at`, facing +Y, in the hero's area (so updated: a ring's refresh is its owner's).
pub(crate) fn creature(world: &mut World, row: i32, at: Vec3) -> u32 {
    let area = world.place(world.hero()).unwrap().area;
    let c = world.add(ObjectType::Creature, "c", "c", area, at);
    world.model_state_mut(c).unwrap().appearance = row;
    world.place_mut(c).unwrap().orientation = Vec3::Y;
    c
}

/// The unit direction of a bearing, degrees clockwise from +Y.
pub(crate) fn toward(bearing: f32) -> Vec2 {
    let (s, c) = bearing.to_radians().sin_cos();
    Vec2::new(s, c)
}

/// The point at `bearing` and `distance` from `centre`, at `centre`'s height.
pub(crate) fn at_bearing(centre: Vec3, bearing: f32, distance: f32) -> Vec3 {
    centre + (toward(bearing) * distance).extend(0.0)
}

/// The middle bearing of place `p`.
pub(crate) fn middle(p: usize) -> f32 {
    p as f32 * STEP + STEP / 2.0
}

/// The bearing of `p` from `centre`, in [0, 360).
pub(crate) fn bearing(p: Vec2, centre: Vec2) -> f32 {
    let d = p - centre;
    d.x.atan2(d.y).to_degrees().rem_euclid(360.0)
}

/// The place `p` stands over on a ring centred at `centre`.
pub(crate) fn place_of(p: Vec2, centre: Vec2) -> usize {
    (bearing(p, centre) / STEP) as usize % PLACES
}

/// Ring `ring`'s centre of `target`, as GetMeleeRingPosition answers it.
pub(crate) fn centre(world: &mut World, target: u32, ring: i32) -> Vec3 {
    built_ring_centre(world, &Book, target, ring).expect("the ring")
}

/// `attacker`'s claim on `target`'s rings, every point fitting on level ground at height 0.
pub(crate) fn claim(world: &mut World, attacker: u32, target: u32) -> Option<Vec2> {
    melee_ring_spot(world, &Book, attacker, target, true, &|_, _| Some(0.0))
}

/// `attacker`'s find on `target`'s rings (no claim), every point fitting.
pub(crate) fn find(world: &mut World, attacker: u32, target: u32) -> Option<Vec2> {
    melee_ring_spot(world, &Book, attacker, target, false, &|_, _| Some(0.0))
}

/// `attacker`'s claim with `fits` the walk grid's answer for a point (its height, or none).
pub(crate) fn claim_fitting(
    world: &mut World,
    attacker: u32,
    target: u32,
    fits: &dyn Fn(Vec2) -> Option<f32>,
) -> Option<Vec3> {
    let fit = |p: Vec2, _: f32| fits(p);
    melee_ring_place(world, &Book, attacker, target, true, RingFit::By(&fit))
}

/// `owner`'s own refresh of its rings (its update's), over `walls`.
pub(crate) fn refresh(world: &mut World, owner: u32, walls: &RingWalls<'_>) {
    refresh_melee_ring(world, &Book, owner, Walls::Given(walls));
}

/// `owner`'s refresh with no wall anywhere and the ground at 0.
pub(crate) fn refresh_open(world: &mut World, owner: u32) {
    refresh(world, owner, &RingWalls::open());
}

/// `owner` perceives exactly `ids`.
pub(crate) fn perceive(world: &mut World, owner: u32, ids: &[u32]) {
    world.creature_data_mut(owner).perception.replace(ids.iter().copied());
}

/// The bodies GetCreaturesInMeleeRing lists on place `p` of `owner`'s ring `ring` (the owner facing +Y).
pub(crate) fn bodies_on(world: &World, owner: u32, ring: i32, p: usize) -> Vec<u32> {
    let start = p as f32 * STEP;
    creatures_in_ring(world, owner, start, start + 1.0, false, ring)
}

/// The places of `owner`'s ring 0 that list `body`.
pub(crate) fn places_of(world: &World, owner: u32, body: u32) -> Vec<usize> {
    (0..PLACES)
        .filter(|&p| bodies_on(world, owner, 0, p).contains(&body))
        .collect()
}

/// The place a narrow attacker standing `distance` from ring 0's centre under place `p` is given by a find: `p` itself
/// where the place is free to it, another where it is not, none where no place is.
pub(crate) fn given(world: &mut World, target: u32, p: usize, distance: f32) -> Option<usize> {
    let c = centre(world, target, 0);
    let probe = creature(world, NARROW, at_bearing(c, middle(p), distance));
    find(world, probe, target).map(|q| place_of(q, c.xy()))
}

/// The places of `target`'s ring 0 a narrow attacker from outside every stand distance is refused.
pub(crate) fn refused_from_afar(world: &mut World, target: u32) -> Vec<usize> {
    (0..PLACES)
        .filter(|&p| given(world, target, p, RING_FAR) != Some(p))
        .collect()
}

/// The claimants of ring `ring` of `target`.
pub(crate) fn holders(world: &World, target: u32, ring: usize) -> Vec<u32> {
    claimants(world, target, ring)
}

/// Whether `a` is within [`RING_CLOSE`] of `b`.
pub(crate) fn near(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < RING_CLOSE
}

/// The centre and radius of the ring the strike point takes from `from` (`NearestUsableRing` 0x007CC1A0).
pub(crate) fn nearest(world: &mut World, target: u32, from: Vec3) -> Option<(Vec3, f32)> {
    // A creature never given its model is built at its first ask that can write its rings.
    let _ = built_ring_centre(world, &Book, target, 0);
    nearest_usable_ring(with_book(world).game.world, target, from)
}
