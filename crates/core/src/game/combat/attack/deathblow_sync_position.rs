//! `CCCreature::FindDeathblowSyncPosition`: a large creature's sync spots.

use crate::game::combat::attack::reach;
use crate::math::Quat;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;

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
pub(super) fn deathblow_position_of(
    world: &World,
    tables: Option<&dyn Data>,
    attacker: u32,
    target: u32,
    appearance: i32,
) -> i32 {
    let (Some(a), Some(t), Some(data)) = (world.get(attacker), world.get(target), tables) else {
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
        reach::per_space(world, tables, attacker),
        t.position,
        t.orientation,
        rows,
    ))
}
