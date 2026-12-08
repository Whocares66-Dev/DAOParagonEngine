//! The movie's approval and alert tree fields.

use super::super::openers::{flag, index, join_comma};
use super::{AlertView, Alerts, ApprovalView};
use std::fmt::Write;

impl AlertView {
    /// A member below `Party.Alerts.<n>` or `Party.UberAlerts.<n>`.
    fn field(&self, tail: &[&str]) -> Option<String> {
        Some(match tail {
            ["Type"] => self.kind.to_string(),
            ["New"] => flag(self.new),
            ["WasUber"] => flag(self.was_uber),
            ["IntegerArg"] => self.amount.to_string(),
            ["ObjectID"] => self.object.to_string(),
            ["ObjectID", "Name"] => self.name.clone(),
            ["QuestResRef"] => self.quest_resref.clone(),
            ["QuestName"] => self.quest_name.clone(),
            ["QuestCompleted"] => flag(self.quest_completed),
            ["CustomText"] => self.custom_text.clone(),
            ["CustomIcon"] => self.custom_icon.clone(),
            ["Portrait"] => self.portrait.clone(),
            _ => return None,
        })
    }
}

/// What the tree answers below `Party.Approval`, `Party.Alerts` and `Party.UberAlerts`.
pub fn get(approvals: &[ApprovalView], alerts: &Alerts, rest: &[&str]) -> Option<String> {
    match rest {
        // The lists' notices: their digests (an observer is told when one changes; an alert's `.New` is not in it, so
        // the movie's own write does not rebuild the list).
        ["Approval"] => Some(join_comma(approvals, |out, a| write!(out, "{}:{}", a.id, a.approval))),
        ["Approval", n, field] => {
            let a = approvals.get(index(n)?)?;
            match *field {
                "ObjectID" => Some(a.id.to_string()),
                "Approval" => Some(a.approval.to_string()),
                "Desc" => Some(a.description.clone()),
                _ => None,
            }
        }
        // The notice count first: a rewrite in place changes no field the list shows (paragon-alert.md, "What Paragon
        // lacks" 3).
        ["Alerts"] => {
            let mut digest = format!("{}|", alerts.notified);
            for (i, a) in alerts.list.iter().enumerate() {
                if i > 0 {
                    digest.push(',');
                }
                let _ = write!(digest, "{}:{}:{}", a.kind, a.object, a.amount);
            }
            Some(digest)
        }
        ["UberAlerts"] => Some(format!("{}|{}", alerts.uber_notified, alerts.uber.len())),
        ["Alerts", n, tail @ ..] => alerts.list.get(index(n)?)?.field(tail),
        ["UberAlerts", n, tail @ ..] => alerts.uber.get(index(n)?)?.field(tail),
        _ => None,
    }
}

/// The movie's write of an alert's `.New` (`Party.Alerts.<n>.New`, `Party.UberAlerts.<n>.New`), kept on the alert
/// rather than by its path (the list moves under it): whether the path was one. Not a notice: no digest changes.
pub fn set(alerts: &mut Alerts, path: &str, value: &str) -> bool {
    let (rest, uber) = if let Some(rest) = path.strip_prefix("Party.Alerts.") {
        (rest, false)
    } else if let Some(rest) = path.strip_prefix("Party.UberAlerts.") {
        (rest, true)
    } else {
        return false;
    };
    let Some((n, "New")) = rest.split_once('.') else {
        return false;
    };
    let alert = index(n).and_then(|n| {
        if uber {
            alerts.uber.get_mut(n)
        } else {
            alerts.list.get_mut(n)
        }
    });
    if let Some(a) = alert {
        a.new = value.trim().parse::<f64>().unwrap_or(0.0) != 0.0;
    }
    true
}
