//! syncplaceableanimations (m2da_base 123, Sync Placeable Ambient Animations): one row an interaction with a placeable
//! (sit, lean): where the creature is placed against the placeable, and the clips of its phases.

use super::table;
use crate::tables::Interaction;

table! { syncplaceableanimations = 123 {
    /// Whether the row places the creature, above 0. Absent by reader: `GdaTables::GetSyncPlacement` 0x005CA7B0 answers
    /// false where its read answers false (0x005CA7E0), as for a value not above 0.
    percentage: Float "Percentage" 0x414A699C, absent by reader;
    /// The creature's angle about the placeable, degrees. Absent by reader: `GetSyncPlacement` reads it once Percentage
    /// is above 0 and does not ask its read's answer, so where it is absent its caller's local is left as it was
    /// (`GdaTables::ComputeSyncPlacement` 0x005CA860 sets none before the call, 0x005CA87D): the exe has no value for
    /// it. As `angle_targ` and `distance`.
    angle_atk: Float "AngleATK" 0x92321B14, absent by reader;
    /// The creature's facing against the placeable's, degrees.
    angle_targ: Float "AngleTarg" 0x85FFD766, absent by reader;
    /// The creature's distance from the placeable along the turned orientation.
    distance: Float "Distance" 0x909085DA, absent by reader;
    /// The Enter phase's animation for the side that began the interaction; 0 where absent:
    /// `CSSubActionHandler::GetInteractionAnimation` 0x007A4BC0 sets its out value 0 before the read (0x007A4BFC). As
    /// each clip column of the row.
    enter: Int "Enter" 0x90674659, absent 0;
    /// The Enter phase's animation for the other side.
    enter_sync: Int "EnterSync" 0x57BC1D1B, absent 0, not shipped;
    /// The pose phase's animation of pose 1, the side that began it (`pose%s%d` formatted, 0x007A4CC2).
    pose1: Int "Pose1" 0x5B1B2015, absent 0;
    pose2: Int "Pose2" 0x703673D6, absent 0;
    pose3: Int "Pose3" 0x692D4297, absent 0;
    /// The pose phase's animation of pose 1, the other side.
    pose_sync1: Int "PoseSync1" 0x4C76B96B, absent 0, not shipped;
    pose_sync2: Int "PoseSync2" 0x675BEAA8, absent 0, not shipped;
    pose_sync3: Int "PoseSync3" 0x7E40DBE9, absent 0, not shipped;
    /// The Exit phase's animation for the side that began it.
    exit: Int "Exit" 0x1725FA61, absent 0;
    /// The Exit phase's animation for the other side.
    exit_sync: Int "ExitSync" 0xA717B7E2, absent 0, not shipped;
} }

/// The row's clip columns as `CSSubActionHandler::GetInteractionAnimation` 0x007A4BC0 reads them for an interaction
/// with a placeable.
pub const INTERACTION: Interaction = Interaction {
    table: ID,
    enter,
    enter_sync,
    poses: [pose1, pose2, pose3],
    pose_syncs: [pose_sync1, pose_sync2, pose_sync3],
    exit,
    exit_sync,
};
