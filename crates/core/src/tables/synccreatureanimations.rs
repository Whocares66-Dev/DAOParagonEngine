//! synccreatureanimations (m2da_base 124, Sync Creature Ambient Animations): one row an interaction between two
//! creatures (an embrace): the clips of its phases for the side that began it and for the other.

use super::table;
use crate::tables::Interaction;

table! { synccreatureanimations = 124 {
    /// The Enter phase's animation for the side that began the interaction; 0 where absent:
    /// `CSSubActionHandler::GetInteractionAnimation` 0x007A4BC0 sets its out value 0 before the read (0x007A4BFC). As
    /// each column here.
    enter: Int "Enter" 0x90674659, absent 0;
    /// The Enter phase's animation for the other side.
    enter_sync: Int "EnterSync" 0x57BC1D1B, absent 0;
    /// The pose phase's animation of pose 1, the side that began it (`pose%s%d` formatted, 0x007A4CC2).
    pose1: Int "Pose1" 0x5B1B2015, absent 0;
    pose2: Int "Pose2" 0x703673D6, absent 0;
    pose3: Int "Pose3" 0x692D4297, absent 0;
    /// The pose phase's animation of pose 1, the other side.
    pose_sync1: Int "PoseSync1" 0x4C76B96B, absent 0;
    pose_sync2: Int "PoseSync2" 0x675BEAA8, absent 0;
    pose_sync3: Int "PoseSync3" 0x7E40DBE9, absent 0;
    /// The Exit phase's animation for the side that began it.
    exit: Int "Exit" 0x1725FA61, absent 0;
    /// The Exit phase's animation for the other side.
    exit_sync: Int "ExitSync" 0xA717B7E2, absent 0;
} }

/// The row's clip columns as `CSSubActionHandler::GetInteractionAnimation` 0x007A4BC0 reads them for an interaction with
/// a creature.
pub const INTERACTION: Interaction = Interaction {
    table: ID,
    enter,
    enter_sync,
    poses: [pose1, pose2, pose3],
    pose_syncs: [pose_sync1, pose_sync2, pose_sync3],
    exit,
    exit_sync,
};
