//! `CCCreature::FindDeathblowSyncPosition`: a large creature's sync spots.

use crate::game::combat::attack::reach::per_space;
use crate::math::Quat;
use crate::math::Vec3;
use crate::scripting::commands::Functions;

/// A large creature's sync placement table row (`GdaTables::GetSyncPlacement` 0x005CA7B0, tables 118 to 122,
/// `synclargecreatures1` to `5`, a row per apr_base ID): where an attacker stands to finish it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyncRow {
    /// `Percentage` (0x414A699C): the row exists for the search only above 0.
    pub percentage: f32,
    /// `Distance` (0x909085DA): from the target, along its orientation turned by `angle_targ`.
    pub distance: f32,
    /// `AngleTarg` (0x85FFD766), degrees.
    pub angle_targ: f32,
}

/// `s_deathblowSyncMaxDistance` (0x00C02208): the most an attacker may stand from a spot, metres.
const DEATHBLOW_SYNC_MAX_DISTANCE: f32 = 1.5;
/// The search's first `best` (0x00B07ECC), a squared distance.
const DEATHBLOW_SYNC_FIRST_BEST: f32 = 65505.0;
/// Table 118, the first of the five (`GetSyncPlacement(i + 0x75)` for i = 1 to 5).
const TABLE_SYNC_PLACEMENT: i32 = 118;

/// Which of a large creature's five sync spots a deathblow's attacker stands at (`CCCreature::FindDeathblowSyncPlacement` 0x006A3780),
/// 0 for none. In order from table 118: a row missing or with a `Percentage` of 0 or less ends the search (0x006A37E1: it does not
/// go on to the next table) with the best so far; the spot is the target's position plus its orientation turned by `-AngleTarg`
/// about +Z, times `Distance`; its squared distance (x, y and z) from the attacker must be under 1.5 m squared and the nearest
/// so far to count, and a spot within the attacker's own radius squared is taken at once. The turn is
/// `Quaternion::FromYawPitchRoll(-AngleTarg, 0, 0)` (0x006A37A5) of `FromAxisAngle` (0x004CBC40) about unit Z by the yaw: for a
/// positive yaw a counter-clockwise turn (its +Y goes to (-sin, cos), as `Quaternion::Yaw` 0x004EE310 reads it), so -`AngleTarg`
/// turns clockwise by `AngleTarg`, `RotateVector` (0x004CB6D0) being the standard rotation.
pub fn deathblow_position(
    attacker: Vec3,
    radius: f32,
    target: Vec3,
    orientation: Vec3,
    rows: [Option<SyncRow>; 5],
) -> u8 {
    let (mut best, mut result) = (DEATHBLOW_SYNC_FIRST_BEST, 0);
    for (i, row) in rows.into_iter().enumerate() {
        let Some(row) = row.filter(|r| r.percentage > 0.0) else {
            return result;
        };
        // 0x006A37A5 `Quaternion::FromYawPitchRoll(-AngleTarg, 0, 0)`, degrees, then `RotateVector` of the target's
        // orientation (+0x130).
        let turned = Quat::from_yaw_pitch_roll(-row.angle_targ, 0.0, 0.0).rotate(orientation);
        let d2 = (target + turned * row.distance).distance_squared(attacker);
        if d2 < DEATHBLOW_SYNC_MAX_DISTANCE * DEATHBLOW_SYNC_MAX_DISTANCE && d2 < best {
            (best, result) = (d2, i as u8 + 1);
            if d2 < radius * radius {
                return result;
            }
        }
    }
    result
}

/// [`deathblow_position`] for two creatures of the world: the rows are the target's apr_base ID's in tables 118 to 122, its
/// orientation the facing's (-sin, cos, 0), the radius the attacker's personal space.
pub(super) fn deathblow_position_of(f: &Functions<'_>, attacker: u32, target: u32, appearance: i32) -> i32 {
    let (Some(a), Some(t), Some(data)) = (f.world.get(attacker), f.world.get(target), f.data) else {
        return 0;
    };
    let rows = std::array::from_fn(|i| {
        let table = TABLE_SYNC_PLACEMENT + i as i32;
        let float = |column: &str| data.m2da_float(table, column, appearance, "");
        Some(SyncRow {
            percentage: float("Percentage")?,
            distance: float("Distance")?,
            angle_targ: float("AngleTarg")?,
        })
    });
    i32::from(deathblow_position(
        a.position,
        per_space(f, attacker),
        t.position,
        t.orientation,
        rows,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TABLE_APPEARANCE;
    use crate::game::combat::attack::deathblow_start::deathblow_choice;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// The deathblow's attacker takes the nearest of the large creature's sync spots within 1.5 m, and a spot table with no row (or
    /// a Percentage of 0) ends the search whatever the later tables hold (`FindDeathblowSyncPlacement` 0x006A3780).
    #[test]
    fn the_nearest_spot_within_one_and_a_half_metres_is_chosen_and_a_missing_row_ends_the_search() {
        let row = |distance| {
            Some(SyncRow {
                percentage: 0.1,
                distance,
                angle_targ: 0.0,
            })
        };
        let at = |rows, radius| {
            deathblow_position(
                Vec3::new(0.0, 2.0, 0.0),
                radius,
                Vec3::ZERO,
                Vec3::new(0.0, 1.0, 0.0),
                rows,
            )
        };
        let none = Some(SyncRow {
            percentage: 0.0,
            distance: 2.0,
            angle_targ: 0.0,
        });
        // Spots 1.0, 1.8 and 2.2 m out: the attacker at 2.0 is nearest the second, and keeps it against the third's tie.
        assert_eq!(at([row(1.0), row(1.8), row(2.2), None, None], 0.1), 2);
        // A spot within the attacker's own radius is taken at once.
        assert_eq!(at([row(1.0), row(1.99), row(2.0), None, None], 0.3), 2);
        // Too far for all: none.
        assert_eq!(at([row(0.1), row(0.2), None, None, None], 0.3), 0);
        // The search stops at the first table with no row, or no Percentage, though the fourth would fit.
        assert_eq!(at([row(0.1), None, row(2.0), row(2.0), row(2.0)], 0.3), 0);
        assert_eq!(at([row(1.0), none, row(2.0), row(2.0), row(2.0)], 0.3), 1);
    }

    /// A sync row of Percentage 1 whose spot is `distance` along the target's orientation turned by `angle_targ`.
    fn sync_row(distance: f32, angle_targ: f32) -> Option<SyncRow> {
        Some(SyncRow {
            percentage: 1.0,
            distance,
            angle_targ,
        })
    }

    /// [`deathblow_position`] of an attacker at `attacker` of `radius`, the target at the origin looking along +y.
    fn spot_of(attacker: Vec3, radius: f32, rows: [Option<SyncRow>; 5]) -> u8 {
        deathblow_position(attacker, radius, Vec3::ZERO, Vec3::Y, rows)
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: the answer is the 1-based index of the table the chosen spot is from (tables
    /// 118 to 122, `GetSyncPlacement(i + 0x75)` at 0x006A37D3).
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_answers_the_tables_one_based_index() {
        let at = Vec3::new(0.0, 2.0, 0.0);
        let far = sync_row(-2.0, 0.0);
        assert_eq!(spot_of(at, 0.1, [far, far, sync_row(2.0, 0.0), None, None]), 3);
        assert_eq!(spot_of(at, 0.1, [far, far, far, far, sync_row(2.0, 0.0)]), 5);
        assert_eq!(spot_of(at, 0.1, [sync_row(2.0, 0.0), far, far, far, far]), 1);
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: a table whose row is missing or whose Percentage is 0 or less
    /// (`GetSyncPlacement` false) ends the search at once (0x006A37E1) with the best so far, a later nearer spot unread.
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_a_row_without_percentage_ends_the_search() {
        let at = Vec3::new(0.0, 2.0, 0.0);
        let with = |percentage| {
            Some(SyncRow {
                percentage,
                distance: 2.0,
                angle_targ: 0.0,
            })
        };
        let first = sync_row(1.5, 0.0);
        for stop in [None, with(0.0), with(-1.0)] {
            assert_eq!(
                spot_of(at, 0.1, [first, stop, sync_row(2.0, 0.0), None, None]),
                1,
                "{stop:?}"
            );
            assert_eq!(
                spot_of(at, 0.1, [stop, sync_row(2.0, 0.0), None, None, None]),
                0,
                "{stop:?}"
            );
        }
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: the spot is the target's position plus its orientation turned by
    /// `FromYawPitchRoll(-AngleTarg, 0, 0)` times `Distance`: AngleTarg -90 puts a target looking along +y's spot along -x,
    /// and the target's own position is added.
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_the_spot_is_from_the_target_along_its_turned_orientation() {
        let rows = [sync_row(1.0, -90.0), None, None, None, None];
        assert_eq!(spot_of(Vec3::new(-1.0, 0.0, 0.0), 0.1, rows), 1);
        assert_eq!(spot_of(Vec3::new(1.0, 0.0, 0.0), 0.1, rows), 0);
        let target = Vec3::new(10.0, 20.0, 0.0);
        let straight = [sync_row(1.0, 0.0), None, None, None, None];
        assert_eq!(
            deathblow_position(Vec3::new(10.0, 21.0, 0.0), 0.1, target, Vec3::Y, straight),
            1
        );
        assert_eq!(
            deathblow_position(Vec3::new(0.0, 1.0, 0.0), 0.1, target, Vec3::Y, straight),
            0
        );
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: a spot counts only strictly within `s_deathblowSyncMaxDistance` (0x00C02208) of
    /// the attacker, its squared distance over x, y and z (0x006A3865-0x006A38A4).
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_a_spot_counts_only_within_the_max_distance() {
        let rows = [sync_row(0.0, 0.0), None, None, None, None];
        let max = DEATHBLOW_SYNC_MAX_DISTANCE;
        assert_eq!(spot_of(Vec3::new(0.0, max, 0.0), 0.1, rows), 0);
        assert_eq!(spot_of(Vec3::new(0.0, max - 0.1, 0.0), 0.1, rows), 1);
        // Height counts.
        assert_eq!(spot_of(Vec3::new(0.0, 0.0, max), 0.1, rows), 0);
        assert_eq!(spot_of(Vec3::new(0.0, 0.0, max - 0.1), 0.1, rows), 1);
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: of the spots that count the strictly nearest wins (0x006A38A6), so on a tie
    /// the earlier table keeps it.
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_the_nearest_wins_and_a_tie_keeps_the_earlier() {
        let at = Vec3::new(0.0, 2.0, 0.0);
        // Spots 0.5 m short and 0.5 m past the attacker: a tie.
        assert_eq!(
            spot_of(at, 0.1, [sync_row(1.5, 0.0), sync_row(2.5, 0.0), None, None, None]),
            1
        );
        // 0.5 m, then 0.25 m: the later and nearer.
        assert_eq!(
            spot_of(at, 0.1, [sync_row(1.5, 0.0), sync_row(1.75, 0.0), None, None, None]),
            2
        );
        // 0.25 m, then 0.5 m: the earlier and nearer.
        assert_eq!(
            spot_of(at, 0.1, [sync_row(1.75, 0.0), sync_row(1.5, 0.0), None, None, None]),
            1
        );
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: a counting spot strictly within the attacker's personal space squared (slot
    /// 0x9C, `PersonalSpace` 0x006A21A0, called twice and multiplied, 0x006A38C5-0x006A38F4) is taken at once, a later nearer
    /// spot unread.
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_a_spot_within_personal_space_is_taken_at_once() {
        let at = Vec3::new(0.0, 2.0, 0.0);
        let rows = [sync_row(1.5, 0.0), sync_row(2.0, 0.0), None, None, None];
        // 0.5 m out: inside a 0.6 personal space, taken.
        assert_eq!(spot_of(at, 0.6, rows), 1);
        // On a 0.5 personal space's edge: not within, the search goes on to the exact spot.
        assert_eq!(spot_of(at, 0.5, rows), 2);
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: 0 when no spot counts (`local_7c` 0 at 0x006A379B, returned at 0x006A3909).
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_answers_zero_when_no_spot_counts() {
        let at = Vec3::new(0.0, 2.0, 0.0);
        assert_eq!(spot_of(at, 0.1, [None; 5]), 0);
        let far = sync_row(-2.0, 0.0);
        assert_eq!(spot_of(at, 0.1, [far; 5]), 0);
    }

    /// `Commands::DeathblowStart` (0x00745E10) asks `FindDeathblowSyncPlacement` 0x006A3780 for a large creature (ValidDeathBlows
    /// 2): the rows read are the target's appearance row (+0x7B0 +0x58) of tables 118 to 122, and the radius is the attacker's
    /// PerSpace (`PersonalSpace` 0x006A21A0), not the target's.
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_reads_the_targets_row_and_the_attackers_personal_space() {
        /// Fixture: the target's apr_base row, the one the sync tables hold.
        const LARGE: i32 = 7;
        /// Fixture: another large creature's row, with no sync rows.
        const OTHER: i32 = 8;
        /// Fixture: the attacker's apr_base row.
        const ATTACKER_ROW: i32 = 2;
        /// The attacker's and the target's `PerSpace` 0.6, any other row 0.35; the sync tables 118 to 122's rows of the
        /// target: table 118's spot 1.5 m out, 119's 2.0 and so on by 0.5: the attacker 2 m out is 0.5 m from the first.
        const LARGE_TABLES: crate::test_support::Tables = crate::test_support::Tables {
            ints: &[
                (TABLE_APPEARANCE, "ValidDeathBlows", LARGE, 2),
                (TABLE_APPEARANCE, "ValidDeathBlows", OTHER, 2),
            ],
            floats: &[
                (TABLE_APPEARANCE, "PerSpace", ATTACKER_ROW, 0.6),
                (TABLE_APPEARANCE, "PerSpace", LARGE, 0.6),
                (TABLE_APPEARANCE, "PerSpace", crate::test_support::ANY, 0.35),
                (TABLE_SYNC_PLACEMENT, "Percentage", LARGE, 1.0),
                (TABLE_SYNC_PLACEMENT, "AngleTarg", LARGE, 0.0),
                (TABLE_SYNC_PLACEMENT, "Distance", LARGE, 1.5),
                (TABLE_SYNC_PLACEMENT + 1, "Percentage", LARGE, 1.0),
                (TABLE_SYNC_PLACEMENT + 1, "AngleTarg", LARGE, 0.0),
                (TABLE_SYNC_PLACEMENT + 1, "Distance", LARGE, 2.0),
                (TABLE_SYNC_PLACEMENT + 2, "Percentage", LARGE, 1.0),
                (TABLE_SYNC_PLACEMENT + 2, "AngleTarg", LARGE, 0.0),
                (TABLE_SYNC_PLACEMENT + 2, "Distance", LARGE, 2.5),
                (TABLE_SYNC_PLACEMENT + 3, "Percentage", LARGE, 1.0),
                (TABLE_SYNC_PLACEMENT + 3, "AngleTarg", LARGE, 0.0),
                (TABLE_SYNC_PLACEMENT + 3, "Distance", LARGE, 3.0),
                (TABLE_SYNC_PLACEMENT + 4, "Percentage", LARGE, 1.0),
                (TABLE_SYNC_PLACEMENT + 4, "AngleTarg", LARGE, 0.0),
                (TABLE_SYNC_PLACEMENT + 4, "Distance", LARGE, 3.5),
            ],
            ..crate::test_support::Tables::NONE
        };
        let placement = |target_row: i32, attacker_row: i32| {
            let mut w = World::default();
            let a = w.add(ObjectType::Creature, "a", "a", 0, Vec3::new(0.0, 2.0, 0.0));
            w.get_mut(a).unwrap().appearance = attacker_row;
            let t = w.add(ObjectType::Creature, "t", "t", 0, Vec3::ZERO);
            w.get_mut(t).unwrap().appearance = target_row;
            w.get_mut(t).unwrap().set_facing(0.0);
            let mut f = Functions::new(&mut w);
            f.data = Some(&LARGE_TABLES);
            deathblow_choice(&f, a, t, 0, false, Some((1, 1)), None, None, &mut || 0).placement
        };
        // Within the attacker's 0.6: the first spot at once.
        assert_eq!(placement(LARGE, ATTACKER_ROW), 1);
        // An attacker of 0.35 (the target still 0.6): the search goes on to the exact second spot.
        assert_eq!(placement(LARGE, ATTACKER_ROW + 1), 2);
        // A target row with no sync rows: none, which the start makes the first.
        assert_eq!(placement(OTHER, ATTACKER_ROW), 1);
    }
}

/// The attack command's contracts: how `Commands::AttackStart` (0x00742FD0) chooses the approach and its range
/// (`CCCreature::HasRangedWeapon` 0x006A2AD0), a creature's personal space (`CCCreature::PersonalSpace` 0x006A21A0), the turn to
/// face (`CSSubActionHandler::TurnToward` 0x007A51F0), the swing's every-run tests (`CSSubActionHandler::Swing` 0x007A87C0) and
/// the melee ring's claim (`CCCreature::MeleeRingSpot` 0x006A8EE0).
#[cfg(test)]
mod combat_tests {
    use crate::math::Vec3;

    /// `CCCreature::FindDeathblowSyncPlacement` 0x006A3780: the spot is the target's position plus `Distance` along its orientation turned
    /// by `FromYawPitchRoll(-AngleTarg, 0, 0)` (0x006A37A5), the engine's quaternion turn: AngleTarg 90 puts a target looking along +y's spot
    /// along +x, and a spot over 1.5 m from the attacker (`s_deathblowSyncMaxDistance`, 0x00C02208) is none.
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_turns_the_orientation_by_minus_angle_targ() {
        use crate::game::combat::attack::deathblow_sync_position::SyncRow;
        use crate::game::combat::attack::deathblow_sync_position::deathblow_position;
        use crate::math::Quat;
        /// Fixture: angle targ.
        const ANGLE_TARG: f32 = 90.0;
        /// Fixture: tolerance.
        const TOLERANCE: f32 = 1e-5;
        /// Fixture: attacker radius.
        const ATTACKER_RADIUS: f32 = 0.5;
        const EAST: Vec3 = Vec3::new(1.0, 0.0, 0.0);
        const WEST: Vec3 = Vec3::new(-1.0, 0.0, 0.0);
        const NORTH: Vec3 = Vec3::new(0.0, 1.0, 0.0);
        let row = SyncRow {
            percentage: 1.0,
            distance: 1.0,
            angle_targ: ANGLE_TARG,
        };
        let rows = [Some(row), None, None, None, None];
        let expected = Quat::from_yaw_pitch_roll(-ANGLE_TARG, 0.0, 0.0).rotate(NORTH);
        assert!(
            (expected.x - 1.0).abs() < TOLERANCE && expected.y.abs() < TOLERANCE,
            "{expected:?}"
        );
        assert_eq!(deathblow_position(EAST, ATTACKER_RADIUS, Vec3::ZERO, NORTH, rows), 1);
        assert_eq!(deathblow_position(WEST, ATTACKER_RADIUS, Vec3::ZERO, NORTH, rows), 0);
    }
}
