//! Gifts and approval in the game's interface: the party's approval records and alerts as the movies read them
//! (`Party.Approval`, `Party.Alerts`, `Party.UberAlerts`). Moved from the app's ui/approval.rs (#392); what was taken
//! from where is in that file's head (inventory.gfx's and notifications.gfx's ActionScript; `Notifications`
//! party+0x330, 0x006298F0 and its neighbours).

mod alerts;
mod movie;
mod notifications;

pub use alerts::{ALERT_APPROVAL, ALERT_AREA_UNLOCKED, ALERT_LEVEL_UP, ALERT_SPEC_UNLOCKED, AlertView, Alerts};
pub use movie::{get, set};

/// A follower's approval record (`Party.Approval.<n>`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApprovalView {
    pub id: u32,
    pub approval: i32,
    /// The record's Desc: SetFollowerApprovalDescription's string, as text.
    pub description: String,
}

#[cfg(test)]
mod tests;
