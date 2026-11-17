//! A death effect's unfinished death. To go to `game/effects/`.

/// A creature a death effect took, whose death is not finished yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dying {
    pub creature: u32,
    /// The death effect's creator, the killer EVENT_TYPE_DEATH carries.
    pub killer: u32,
    /// When the death is finished (the world's time): the end of its ExecuteEffect's step (sub-action 51, 0x007AAC10, whose
    /// first tick sets the timer and whose later ticks raise DEATH once it is out). None while that command is gone, ended
    /// before DEATH by a clear of static commands (`ClearCurrentCommand` 0x0073C730) or a deactivation: no DEATH comes until
    /// the creature's update queues the command again (0x006BE6FF) and its first tick starts the step afresh.
    pub due: Option<f64>,
}
