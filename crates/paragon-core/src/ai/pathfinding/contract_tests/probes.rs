//! `CCArea`'s probe and line test about a spot: the ray IsLocationSafe casts against the creatures' capsules
//! (`IsSegmentClearExceptMover` 0x0067CFA0 over `IsLocationSafe` 0x0073DE70), the creatures' discs a segment is tested
//! against (`IsSegmentClearOfCreatures` 0x0073D780), and which creatures a probe lists.

use super::*;
use crate::world::placement::segment_clear_of_creatures;

/// The mover's radius every segment here is tested with, and each creature's disc's.
const RADIUS: f32 = 0.3;

/// When IsLocationSafe's ray is tested against a creature, the area shall immediately count it met only where the ray
/// comes within its capsule's radius of the capsule's upright segment. [IsSegmentClearExceptMover 0x0067CFA0 over
/// IsLocationSafe 0x0073DE70's ray; CreatePhysicsController 0x006B1ED0's capsule]
#[test]
fn a_ray_meets_a_creature_only_within_its_capsules_radius() {
    struct Ray {
        name: &'static str,
        feet: Vec3,
        from_z: f32,
        met: bool,
    }
    // s = 0.3: from (-0.3, -0.3) to (0.3, 0.3), rising 0.6, about a spot `from_z` above the ground.
    #[rustfmt::skip]
    let rays = [
        Ray { name: "a creature standing inside the footprint", feet: Vec3::ZERO, from_z: 0.5, met: true },
        Ray { name: "a creature beside it", feet: Vec3::new(2.0, 0.0, 0.0), from_z: 0.5, met: false },
        Ray { name: "a ray over the creature's head", feet: Vec3::ZERO, from_z: 3.0, met: false },
    ];
    for ray in rays {
        let placed = Placed {
            controller: Controller::new(1.7, 0.5),
            feet: ray.feet,
        };
        let (from, to) = (Vec3::new(-0.3, -0.3, ray.from_z), Vec3::new(0.3, 0.3, ray.from_z + 0.6));
        let entry = placed.ray_entry(from, to - from, from.distance(to));
        assert_eq!(entry.is_some(), ray.met, "{}", ray.name);
    }
}

/// When a spot is tested with the creature check, the area shall immediately refuse it if its diagonal (x - s, y - s)
/// to (x + s, y + s) meets a creature's disc; with no discs, none. [IsLocationSafe 0x0073DE70: 0x0073DF19-0x0073DF42;
/// IsSegmentClearOfCreatures 0x0073D780]
#[test]
fn a_spot_is_refused_when_its_diagonal_meets_a_creatures_disc() {
    let near = SafeProbe {
        half: RADIUS,
        discs: vec![disc(9, 0.5, 0.0)],
        ..SafeProbe::default()
    };
    // The diagonal's nearest point is 0.35 from the disc's centre, inside the reach (0.3 + 0.3 + 0.01).
    assert!(
        !near.creatures_clear(Vec2::ZERO),
        "a disc within the reach of the diagonal"
    );
    assert!(near.creatures_clear(Vec2::new(-2.0, 0.0)), "a disc past it");
    assert!(
        SafeProbe::default().creatures_clear(Vec2::ZERO),
        "the check off: no discs"
    );
}

/// If a segment's ends lie within 1e-6 of each other in x and in y, then the area shall immediately answer it clear of
/// every creature. [IsSegmentClearOfCreatures 0x0073D780: 0x0073D7A7-0x0073D7EF, the double at 0x00AE09B0]
#[test]
fn a_segment_of_no_length_is_clear_of_every_creature() {
    struct Ends {
        name: &'static str,
        to: (f32, f32),
        clear: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Ends { name: "the same point", to: (0.0, 0.0), clear: true },
        Ends { name: "1e-6 apart in y, the bound included", to: (0.0, 1e-6), clear: true },
        Ends { name: "5e-7 apart in x and in y", to: (5e-7, 5e-7), clear: true },
        Ends { name: "2e-6 apart in y: a segment", to: (0.0, 2e-6), clear: false },
    ];
    for row in rows {
        let to = Vec2::new(row.to.0, row.to.1);
        let on = [disc(1, 0.0, 0.0), disc(2, 0.2, 0.0)];
        assert_eq!(
            segment_clear_of_creatures(Vec2::ZERO, to, RADIUS, &on),
            row.clear,
            "{}",
            row.name
        );
    }
}

/// When a segment is tested against a creature, the area shall immediately count it met where the segment comes within
/// the reach, the creature's radius plus the mover's plus 0.01. [IsSegmentClearOfCreatures 0x0073D780: 0x0073D819,
/// 0x0073DAB7, 0x0073DB17-0x0073DB37, 0x0073DC46-0x0073DC6E (a vertical segment, each bound included), 0x0073DCF4 (any
/// other line, strictly under the reach), 0x0073DD57-0x0073DDCD (past an end)]
#[test]
fn a_segment_meets_a_creature_within_the_two_radii_and_the_margin() {
    struct Meet {
        name: &'static str,
        from: (f32, f32),
        to: (f32, f32),
        centre: (f32, f32),
        met: bool,
    }

    let reach = 0.61; // 0.3 m per creature and the 0.01 m margin at 0x0073D819.
    #[rustfmt::skip]
    let rows = [
        Meet { name: "a level line, just inside the reach", from: (0.0, 0.0), to: (4.0, 0.0), centre: (2.0, reach - 0.001), met: true },
        Meet { name: "a level line, just past the reach", from: (0.0, 0.0), to: (4.0, 0.0), centre: (2.0, reach + 0.001), met: false },
        Meet { name: "the radii alone are not the reach", from: (0.0, 0.0), to: (4.0, 0.0), centre: (2.0, 0.605), met: true },
        Meet { name: "a level line touching the reach above", from: (0.0, 0.0), to: (4.0, 0.0), centre: (2.0, reach), met: false },
        Meet { name: "a level line touching the reach below", from: (0.0, 0.0), to: (4.0, 0.0), centre: (2.0, -reach), met: false },
        Meet { name: "a diagonal 0.5 / sqrt 2 off", from: (0.0, 0.0), to: (4.0, 4.0), centre: (2.0, 2.5), met: true },
        Meet { name: "a diagonal 4 / sqrt 2 off", from: (0.0, 0.0), to: (4.0, 4.0), centre: (4.0, 0.0), met: false },
        Meet { name: "a vertical segment, the reach to its right", from: (0.0, 0.0), to: (0.0, 4.0), centre: (reach, 2.0), met: true },
        Meet { name: "a vertical segment, the reach to its left", from: (0.0, 0.0), to: (0.0, 4.0), centre: (-reach, 2.0), met: true },
        Meet { name: "a vertical segment, just past the reach", from: (0.0, 0.0), to: (0.0, 4.0), centre: (reach + 0.001, 2.0), met: false },
        Meet { name: "past a vertical segment's upper end, within", from: (0.0, 0.0), to: (0.0, 4.0), centre: (0.0, 4.5), met: true },
        Meet { name: "past a vertical segment's upper end, beyond", from: (0.0, 0.0), to: (0.0, 4.0), centre: (0.0, 4.7), met: false },
        Meet { name: "past a vertical segment's lower end, within", from: (0.0, 0.0), to: (0.0, 4.0), centre: (0.0, -0.5), met: true },
        Meet { name: "past a vertical segment's lower end, beyond", from: (0.0, 0.0), to: (0.0, 4.0), centre: (0.0, -0.7), met: false },
        Meet { name: "a vertical segment reversed, within", from: (0.0, 4.0), to: (0.0, 0.0), centre: (0.0, 4.5), met: true },
        Meet { name: "a vertical segment reversed, beyond", from: (0.0, 4.0), to: (0.0, 0.0), centre: (0.0, 4.7), met: false },
        Meet { name: "past a level line's far end, within", from: (0.0, 0.0), to: (4.0, 0.0), centre: (4.5, 0.0), met: true },
        Meet { name: "past a level line's far end, beyond", from: (0.0, 0.0), to: (4.0, 0.0), centre: (4.7, 0.0), met: false },
        Meet { name: "past a level line's near end, within", from: (0.0, 0.0), to: (4.0, 0.0), centre: (-0.5, 0.0), met: true },
        Meet { name: "past a level line's near end, beyond", from: (0.0, 0.0), to: (4.0, 0.0), centre: (-0.7, 0.0), met: false },
        Meet { name: "a level line reversed, within", from: (4.0, 0.0), to: (0.0, 0.0), centre: (4.5, 0.0), met: true },
        Meet { name: "0.3 sqrt 2 past a diagonal's end", from: (0.0, 0.0), to: (4.0, 4.0), centre: (4.3, 4.3), met: true },
        Meet { name: "0.6 sqrt 2 past a diagonal's end", from: (0.0, 0.0), to: (4.0, 4.0), centre: (4.6, 4.6), met: false },
        Meet { name: "a creature off the line by more than the reach", from: (0.0, 0.0), to: (4.0, 0.0), centre: (1.0, 1.0), met: false },
        Meet { name: "a creature past the far end", from: (0.0, 0.0), to: (4.0, 0.0), centre: (9.0, 0.0), met: false },
        Meet { name: "a creature 3 m off", from: (0.0, 0.0), to: (4.0, 0.0), centre: (2.0, -3.0), met: false },
    ];
    for row in rows {
        let (from, to) = (Vec2::new(row.from.0, row.from.1), Vec2::new(row.to.0, row.to.1));
        let one = [disc(1, row.centre.0, row.centre.1)];
        assert_eq!(
            !segment_clear_of_creatures(from, to, RADIUS, &one),
            row.met,
            "{}",
            row.name
        );
    }
}

/// When a segment meets any creature of the list, wherever it stands in it, the area shall immediately answer the
/// segment blocked, and clear only when it meets none: IsLocationSafe, the one caller, lets no met creature through.
/// [IsSegmentClearOfCreatures 0x0073D780: 0x0073DC3B, 0x0073DC41, 0x0073DCA9, 0x0073DCAF; IsLocationSafe 0x0073DE70
/// passes 0 for the contact test's modes, 0x0073DF19-0x0073DF21]
#[test]
fn a_segment_is_blocked_by_any_creature_it_meets() {
    struct Row<'a> {
        name: &'static str,
        discs: &'a [Disc],
        clear: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { name: "one met late in the list", discs: &[disc(1, 2.0, 2.0), disc(2, 3.0, 0.1), disc(3, 9.0, 0.0)], clear: false },
        Row { name: "the creature on the start", discs: &[disc(5, 0.0, 0.0)], clear: false },
        Row { name: "the creature at the start's reach", discs: &[disc(1, 0.2, 0.0)], clear: false },
        Row { name: "none met", discs: &[disc(1, 2.0, 2.0), disc(2, 9.0, 0.0)], clear: true },
        Row { name: "no creatures", discs: &[], clear: true },
    ];
    for row in rows {
        assert_eq!(
            segment_clear_of_creatures(Vec2::ZERO, Vec2::new(4.0, 0.0), RADIUS, row.discs),
            row.clear,
            "{}",
            row.name
        );
    }
}

/// When a place's safety is tested with the creature check for a mover, the creature the mover's path last walked to
/// shall not count as a blocker, during that walk and after it has stopped; every other creature there shall.
/// [IsSegmentClearOfCreatures 0x0073D780: `id != target` at 0x0073DA4B, the path's +0x94; MoveUpdate 0x007A9130 writes
/// it at 0x007A92BB-0x007A92DA; MovementPath::Clear 0x00A62F30 does not clear it]
#[test]
fn the_creature_a_mover_last_walked_to_is_no_blocker_of_its_safe_place() {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let walked_to = in_room(&mut w, area, Vec3::new(1.0, 0.0, 0.0));
    let bystander = in_room(&mut w, area, Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(probe_discs(&w, hero, &[walked_to, bystander]), [walked_to, bystander]);
    w.insert_path_target(hero, walked_to);
    assert_eq!(probe_discs(&w, hero, &[walked_to, bystander]), [bystander]);
    // Another mover's walk target is nothing to this one.
    assert_eq!(probe_discs(&w, bystander, &[walked_to]), [walked_to]);
}

/// When a mover's probe is gathered with the creature check, the area shall immediately list as discs only the active
/// creatures shown in their rooms and not stealthed. [IsSegmentClearOfCreatures 0x0073D780's filters: IsDead +0x1D0,
/// GetEffectsEmit +0x138, the member's IsActive +0x6C; the shown-in-room flag 0x006BD591]
#[test]
fn a_probes_discs_are_the_active_creatures_shown_and_not_stealthed() {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let a = in_room(&mut w, area, Vec3::new(1.0, 0.0, 0.0));
    let b = in_room(&mut w, area, Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(probe_discs(&w, hero, &[a, b]), [a, b], "both active and shown");
    w.creature_data_mut(b).concealment.stealth_mode = 1;
    assert_eq!(probe_discs(&w, hero, &[a, b]), [a], "a stealthed one is no disc");
    w.creature_data_mut(b).concealment.stealth_mode = 0;
    crate::world::creature::room_visibility::set_shown_in_room(&mut w, b, false);
    assert_eq!(
        probe_discs(&w, hero, &[a, b]),
        [a],
        "one in a room out of view is no disc"
    );
    w.activity_mut(a).unwrap().active = false;
    assert!(probe_discs(&w, hero, &[a, b]).is_empty(), "an inactive one is no disc");
}

/// IsSegmentClearOfCreatures 0x0073D780 starts at FindObjectIndexByX 0x0067CD00 of minX - 6.
/// A large creature left of that index is skipped even when its radius reaches the diagonal.
#[test]
fn geometry_proof_disc_scan_respects_the_lower_x_bound() {
    let mut giant = disc(1, -6.5, 0.0);
    giant.radius = 7.0;
    let probe = SafeProbe {
        half: RADIUS,
        discs: vec![giant, disc(2, 0.0, 10.0), disc(3, 7.0, 10.0)],
        ..SafeProbe::default()
    };
    assert!(probe.creatures_clear(Vec2::ZERO));
}

/// IsSegmentClearExceptMover 0x0067CFA0 casts from the high corner. The mover is hit first.
#[test]
fn geometry_proof_nearer_mover_masks_the_other_controller() {
    let body = |offset| Placed {
        controller: Controller {
            radius: 0.1,
            height: 1.0,
            above: 0.9,
        },
        feet: Vec3::new(offset, offset, 0.0),
    };
    let probe = SafeProbe {
        half: 0.35,
        mover: Some(body(0.25)),
        others: vec![body(-0.1)],
        ..SafeProbe::default()
    };
    assert!(probe.ray_clear(Vec3::ZERO, |_, _| None));
}
