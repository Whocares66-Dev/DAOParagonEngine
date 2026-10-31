//! Gifts and approval in the game's interface: the party's approval records as the movies read them (`Party.Approval`), the
//! gift the inventory gives (`GameModeController.GiftItem`), and the floating "approval changed" alert of the notifications
//! movie (`Party.Alerts`).
//!
//! What was taken from where:
//! - inventory.gfx's ActionScript (FFDec export of the install's movie): `CreatureUtils.GetApprovalInfo` walks
//!   `Party.Approval.<n>` for the selected character's id (`.ObjectID`, `.Approval`, `.Desc`); a record found is what lets
//!   a gift be given (`Item.CanGift`: the record there and the item's BaseItemID 109, bitm_base's gift). A gift is given by
//!   the item's radial menu (`RadialMenu`'s RADIAL_BUTTON_GIFT, shown for a gift in the backpack, disabled without a record)
//!   or by dropping it on the paperdoll (`PaperDoll.AcceptDrop`): both send `GameModeController.GiftItem <GUI.SelectedChar.ID>
//!   <item>`, the follower being the one selected in the party bar. The page's approval bar (`ApprovalBar`) observes
//!   `Party.Approval` and shows the change as its own floating "+N" / "-N" over the bar.
//! - The engine: GiftItemMessage is GameModeGUI's (0x00718210, DAOLib dev/message_handlers.csv), paragon-script's
//!   `gift_item`; the scripts move the item and change the approval. AdjustFollowerApproval with bNotify queues a type-8
//!   notification on the party (party+0x330, 0x006298F0, DAOLib dev/script_commands/Party.md), a pending one for the same
//!   follower taking the amount and going if the sum is 0: here paragon-script's notices, taken each frame into the
//!   alert list.
//! - notifications.gfx's ActionScript: `NotificationArea` observes `Party.Alerts` and lists each `.Type` (8 approval), plays
//!   its sound and writes `.New` 0 for a new one; `Alert` writes "<LOC_APPROVAL_INCREASED with .ObjectID.Name> (+N)" (or
//!   decreased) from `.IntegerArg`, fades after five seconds and sends `Party.HideAlert <type>` (CCParty's HideAlertMessage,
//!   0x0062F220, not read: the first alert of the type is taken off here, inferred).

use crate::conversation::dialogue::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use daolib_sys::Creature;

/// The alert type of an approval change (Alert.as's ALERT_APPROVAL).
pub const ALERT_APPROVAL: i32 = 8;

/// The alert type of items received (Alert.as's 3: notifications.gfx shows LOC_ITEMS_RECEIVED itself), raised as the
/// add-ins' list scripts hand their items over (DAOLib dev/LOAD_EVENTS.md "The add-ins' list scripts (PRCSCR)").
pub const ALERT_ITEMS_RECEIVED: i32 = 3;

/// A follower's approval record (`Party.Approval.<n>`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApprovalView {
    pub id: u32,
    pub approval: i32,
    /// The record's Desc: SetFollowerApprovalDescription's string, as text.
    pub description: String,
}

/// One of the party's alerts (`Party.Alerts.<n>`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AlertView {
    pub kind: i32,
    /// The creature it is about (`.ObjectID`) and its name (`.ObjectID.Name`).
    pub object: u32,
    pub name: String,
    /// `.IntegerArg`: the approval's amount.
    pub amount: i32,
    /// Not yet shown (the movie writes 0 once it has played it in).
    pub new: bool,
}

/// What the tree answers below `Party.Approval` and `Party.Alerts`.
pub fn get(approvals: &[ApprovalView], alerts: &[AlertView], rest: &[&str]) -> Option<String> {
    match rest {
        // The lists' notices: their digests (an observer is told when one changes; an alert's `.New` is not in it, so the
        // movie's own write does not rebuild the list).
        ["Approval"] => Some(
            approvals
                .iter()
                .map(|a| format!("{}:{}", a.id, a.approval))
                .collect::<Vec<_>>()
                .join(","),
        ),
        ["Approval", n, field] => {
            let a = approvals.get(n.parse::<usize>().ok()?)?;
            match *field {
                "ObjectID" => Some(a.id.to_string()),
                "Approval" => Some(a.approval.to_string()),
                "Desc" => Some(a.description.clone()),
                _ => None,
            }
        }
        ["Alerts"] => Some(
            alerts
                .iter()
                .map(|a| format!("{}:{}:{}", a.kind, a.object, a.amount))
                .collect::<Vec<_>>()
                .join(","),
        ),
        ["Alerts", n, tail @ ..] => {
            let a = alerts.get(n.parse::<usize>().ok()?)?;
            match tail {
                ["Type"] => Some(a.kind.to_string()),
                ["New"] => Some(u8::from(a.new).to_string()),
                ["WasUber"] => Some("0".into()),
                ["IntegerArg"] => Some(a.amount.to_string()),
                ["ObjectID"] => Some(a.object.to_string()),
                ["ObjectID", "Name"] => Some(a.name.clone()),
                ["QuestCompleted"] => Some("0".into()),
                ["CustomText" | "QuestResRef"] => Some(String::new()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The movie's write of an alert's `.New` (`Party.Alerts.<n>.New`), kept on the alert rather than by its path (the list
/// moves under it): whether the path was one.
pub fn set(alerts: &mut [AlertView], path: &str, value: &str) -> bool {
    let Some(rest) = path.strip_prefix("Party.Alerts.") else {
        return false;
    };
    let Some((n, "New")) = rest.split_once('.') else {
        return false;
    };
    if let Some(a) = n.parse::<usize>().ok().and_then(|n| alerts.get_mut(n)) {
        a.new = value.trim().parse::<f64>().unwrap_or(0.0) != 0.0;
    }
    true
}

/// `Party.HideAlert <type>`: the alert has faded out (or was clicked); the first of that type goes.
pub fn hide(alerts: &mut Vec<AlertView>, kind: i32) {
    if let Some(at) = alerts.iter().position(|a| a.kind == kind) {
        alerts.remove(at);
    }
}

/// An approval notice into the list: added to the pending alert for the follower (gone if the sum is 0), as the party's
/// queue merges them, else a new alert.
pub fn notice(alerts: &mut Vec<AlertView>, follower: u32, name: String, amount: i32) {
    match alerts
        .iter()
        .position(|a| a.kind == ALERT_APPROVAL && a.object == follower)
    {
        Some(at) => {
            let sum = alerts[at].amount.saturating_add(amount);
            if sum == 0 {
                alerts.remove(at);
            } else {
                alerts[at].amount = sum;
            }
        }
        None => alerts.push(AlertView {
            kind: ALERT_APPROVAL,
            object: follower,
            name,
            amount,
            new: true,
        }),
    }
}

/// Each frame: the approval records as the world holds them, and the notices the scripts queued taken into the alerts.
pub fn refresh(mut world: ResMut<ScriptWorld>, tree: Res<SharedTree>, talks: Res<Talks>, install: Res<Install>) {
    let notices = paragon_script::take_approval_notices(&mut world.0);
    let items_received = paragon_script::take_items_alert(&mut world.0);
    let w = &world.0;
    // The follower's name (`.ObjectID.Name`): the scripts' (SetName), else its template's (.utc LocName, a string
    // reference), else its tag. Read once a notice comes.
    let name = |id: u32| {
        let Some(o) = w.get(id) else { return String::new() };
        o.strings
            .get("name")
            .cloned()
            .or_else(|| {
                let g = install
                    .0
                    .read(&format!("{}.utc", o.resref))
                    .ok()
                    .and_then(|b| Creature::parse(&b).ok())?;
                talks.text_of(|strings| g.name_text(strings))
            })
            .unwrap_or_else(|| o.tag.clone())
    };
    let approvals: Vec<ApprovalView> = paragon_script::approval_records(w)
        .into_iter()
        .map(|(id, approval, desc)| {
            let id = id as u32;
            // The record's own description (its strref, kept through saves since #161), else the follower's state.
            let description = desc
                .map(|d| d as i64)
                .or_else(|| {
                    w.get(id)
                        .and_then(|o| o.state.get("approval_description").copied())
                        .map(i64::from)
                })
                .filter(|s| *s > 0)
                .and_then(|s| talks.string(s as u32))
                .unwrap_or_default();
            ApprovalView {
                id,
                approval,
                description,
            }
        })
        .collect();
    let mut tree = tree.0.lock().unwrap();
    tree.approvals = approvals;
    for (follower, amount) in notices {
        info!("gui: approval notice {follower} {amount:+}");
        notice(&mut tree.alerts, follower, name(follower), amount);
    }
    // One items-received alert at a time: the movie shows it until it has played it in.
    if items_received && !tree.alerts.iter().any(|a| a.kind == ALERT_ITEMS_RECEIVED) {
        tree.alerts.push(AlertView {
            kind: ALERT_ITEMS_RECEIVED,
            new: true,
            ..Default::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_merge_and_alerts_read() {
        let mut alerts = Vec::new();
        notice(&mut alerts, 7, "Alistair".into(), 5);
        notice(&mut alerts, 9, "Leliana".into(), -2);
        notice(&mut alerts, 7, "Alistair".into(), 3);
        assert_eq!(alerts.len(), 2);
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "IntegerArg"]).as_deref(), Some("8"));
        assert_eq!(
            get(&[], &alerts, &["Alerts", "0", "ObjectID", "Name"]).as_deref(),
            Some("Alistair")
        );
        assert_eq!(get(&[], &alerts, &["Alerts", "1", "Type"]).as_deref(), Some("8"));
        assert!(set(&mut alerts, "Party.Alerts.1.New", "0"));
        assert_eq!(get(&[], &alerts, &["Alerts", "1", "New"]).as_deref(), Some("0"));
        assert!(!set(&mut alerts, "Party.QuickbarExpandValue", "0"));
        notice(&mut alerts, 9, "Leliana".into(), 2);
        assert_eq!(alerts.len(), 1);
        hide(&mut alerts, ALERT_APPROVAL);
        assert!(alerts.is_empty());
    }

    #[test]
    fn approval_records_read() {
        let a = [ApprovalView {
            id: 12,
            approval: -4,
            description: "Neutral".into(),
        }];
        assert_eq!(get(&a, &[], &["Approval"]).as_deref(), Some("12:-4"));
        assert_eq!(get(&a, &[], &["Approval", "0", "ObjectID"]).as_deref(), Some("12"));
        assert_eq!(get(&a, &[], &["Approval", "0", "Approval"]).as_deref(), Some("-4"));
        assert_eq!(get(&a, &[], &["Approval", "0", "Desc"]).as_deref(), Some("Neutral"));
        assert_eq!(get(&a, &[], &["Approval", "1", "Desc"]), None);
    }
}
