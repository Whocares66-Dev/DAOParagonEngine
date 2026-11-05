//! Script functions of objects in space and of their kinds (dev/plan.md, workstream 3): place,
//! facing and orientation, objects by tag, team, area and shape, creating and destroying them,
//! names and tags; placeables, traps and areas of effect; the plot actions control; plots'
//! summaries; conversations; locals of type resource, location, player and item property; the
//! data tables' rows.
//!
//! An object's and a location's facing is kept as the engine angle, in degrees: its direction in the game's axes (z up,
//! y north) is (-sin, cos), 0 along +y (`Vector::FromAngle` 0x004EAE30, `ToAngle` 0x004EE570). The script's facing
//! (script.ldf's DIRECTION_*: south 0, west 90, north 180, east 270) is 180 minus it, which `GetFacing`, `SetFacing`,
//! `Location` and their kin map at the boundary ([`crate::commands::mirror_facing`], DAOLib
//! dev/script_commands/posorient.md).

mod create;
pub(crate) mod functions;
pub(crate) mod placeables;
pub(super) mod plot_actions;
pub(super) mod shapes;

#[cfg(test)]
mod tests;

/// A placeable's state as its controller numbers it (`GetPlaceableState`), and the one it was in
/// before the last change, for the host's transition animation: the keys in `Object.state`.
pub const PLACEABLE_STATE: &str = "placeable_state";
pub const PLACEABLE_STATE_BEFORE: &str = "placeable_state_before";
/// The use action under way (`GetPlaceableAction`), which the host sets as a use begins and
/// `SetPlaceableActionResult` clears.
pub const PLACEABLE_ACTION: &str = "placeable_action";
/// A placeable's maximum health (+0x670), as SetMaxHealth keeps it (combat.rs); its health is
/// "health" (+0x66C).
pub const MAX_HEALTH: &str = "max_health";
