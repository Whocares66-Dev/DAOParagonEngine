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
//! - notifications.gfx's ActionScript: `NotificationArea` observes `Party.Alerts` and rebuilds every alert on each notice
//!   (`RemoveAllChildren`), plays each new one's sound and writes `.New` 0 for it (one with `.WasUber` set is shown silent,
//!   in its "Default" frame); `Alert` writes "<LOC_APPROVAL_INCREASED with .ObjectID.Name> (+N)" (or decreased) from
//!   `.IntegerArg`, LOC_QUEST_UPDATED or LOC_QUEST_COMPLETED from `.QuestCompleted` for a quest (type 1), fades after five
//!   seconds and sends `Party.HideAlert <type>`; a quest's click sends `GUI.GoToQuest <.QuestResRef> <.QuestCompleted>`
//!   first. `UberNotificationArea` observes `Party.UberAlerts`: a head whose `.New` is 1 is played (`UberAlert` reads
//!   `.Type`, `.QuestName`, `.IntegerArg`, `.CustomText`, `.CustomIcon`) and its `.New` written 0; at the banner's end it
//!   sends `Party.HideUberAlert`.
//! - The engine (paragon-alert.md, "For the port" 6 to 9; gui-16 and gui-17 for the record): the party's alert container
//!   (`Notifications`, party+0x330) holds `Alerts` (+0x68) and `UberAlerts` (+0x84), each an ordered list notified on every
//!   add, rewrite and removal; `Party.HideAlert` is `RemoveByType` (0x0062F220 → 0x00628970), the first of the type taken off.

use crate::conversation::dialogue::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use daolib_sys::Creature;
use paragon_script::GameMode;
use std::collections::VecDeque;

/// The alert type of a quest's update or completion, and of the new-quest banner (Alert.as's ALERT_QUEST).
pub const ALERT_QUEST: i32 = 1;

/// The alert type of an approval change (Alert.as's ALERT_APPROVAL).
pub const ALERT_APPROVAL: i32 = 8;

/// The alert type of a level-up mark (`Notifications::SetLevelUp` 0x00629770: `FindByType(4)`).
pub const ALERT_LEVEL_UP: i32 = 4;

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

/// One of the party's alerts (`Party.Alerts.<n>` or `Party.UberAlerts.<n>`): the engine's `Alert` record (0x180 bytes,
/// `Alert::Alert` 0x00627DD0), of whose eleven members these are the ones Paragon raises.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AlertView {
    pub kind: i32,
    /// The creature it is about (`.ObjectID`, 0xFFFFFFFF in a new record, 0x00627E40) and its name (`.ObjectID.Name`).
    pub object: u32,
    pub name: String,
    /// `.IntegerArg`: the approval's amount; a quest banner's priority (0x0062909B).
    pub amount: i32,
    /// Not yet shown (true from `Alert::Alert`, 0x00627F3B; the movie writes 0 once it has played it in).
    pub new: bool,
    /// `.QuestResRef`, `.QuestName`, `.QuestCompleted` (`Alert::SetQuest` 0x00627D50).
    pub quest_resref: String,
    pub quest_name: String,
    pub quest_completed: bool,
    /// `.WasUber`: raised at a banner's end (`HideUberAlert` 0x00629E50), shown without its sound and slide-in.
    pub was_uber: bool,
}

impl AlertView {
    /// A new record of a type, as `Alert::Alert` (0x00627DD0) leaves it: `New` true, `ObjectID` 0xFFFFFFFF, the rest empty.
    fn of(kind: i32) -> Self {
        Self {
            kind,
            object: u32::MAX,
            new: true,
            ..Default::default()
        }
    }

    /// A member below `Party.Alerts.<n>` or `Party.UberAlerts.<n>`.
    fn field(&self, tail: &[&str]) -> Option<String> {
        Some(match tail {
            ["Type"] => self.kind.to_string(),
            ["New"] => u8::from(self.new).to_string(),
            ["WasUber"] => u8::from(self.was_uber).to_string(),
            ["IntegerArg"] => self.amount.to_string(),
            ["ObjectID"] => self.object.to_string(),
            ["ObjectID", "Name"] => self.name.clone(),
            ["QuestResRef"] => self.quest_resref.clone(),
            ["QuestName"] => self.quest_name.clone(),
            ["QuestCompleted"] => u8::from(self.quest_completed).to_string(),
            ["CustomText" | "CustomIcon" | "Portrait"] => String::new(),
            _ => return None,
        })
    }
}

/// The party's alert container (`Notifications`, party+0x330, built by 0x00629520): `Alerts` (+0x68) and `UberAlerts`
/// (+0x84), and how many times each has been notified (its observers told). The count is in each list's digest, so a
/// rewrite giving the same fields (a second update of the same quest) still reaches the movie.
#[derive(Clone, Debug, Default)]
pub struct Alerts {
    pub list: Vec<AlertView>,
    pub uber: VecDeque<AlertView>,
    /// The creatures whose level-up mark is set, in the order set (the container's vector at +0xC); the type 4 alert shows the last.
    pub level_up: Vec<u32>,
    pub notified: u32,
    pub uber_notified: u32,
}

impl Alerts {
    /// `Alerts` notified (the list's slot +0x24, as at 0x00629CF8).
    fn notify(&mut self) {
        self.notified = self.notified.wrapping_add(1);
    }

    /// `UberAlerts` notified (0x006290BD).
    fn notify_uber(&mut self) {
        self.uber_notified = self.uber_notified.wrapping_add(1);
    }

    /// `PartyAlerts::AddJournalAlert` (0x00629CA0): nothing in the loading mode (GM_LOADING 9, 0x00629CAE); else the party's
    /// one alert of type 1 (`GetOrCreateByType(1)` 0x00629B90: the first found, else a new one appended, `New` true only
    /// then), rewritten in place by `Alert::SetQuest` (0x00627D50, called at 0x00629CD4) and `WasUber` (0x00629CED), and
    /// the list notified (0x00629CF8).
    pub fn journal_alert(&mut self, mode: GameMode, resref: &str, name: &str, completed: bool, was_uber: bool) {
        if mode == GameMode::Loading {
            return;
        }
        let at = match self.list.iter().position(|a| a.kind == ALERT_QUEST) {
            Some(at) => at,
            None => {
                self.list.push(AlertView::of(ALERT_QUEST));
                self.list.len() - 1
            }
        };
        let a = &mut self.list[at];
        a.quest_resref = resref.to_owned();
        a.quest_name = name.to_owned();
        a.quest_completed = completed;
        a.was_uber = was_uber;
        self.notify();
    }

    /// `PartyAlerts::AddUberQuestAlert` (0x00628FE0): a new record (not pooled, not deduplicated, no mode test) of type 1
    /// with the quest, `QuestCompleted` 0 (0x00629083) and `IntegerArg` the priority (0x0062909B), appended to `UberAlerts`
    /// (0x006290B1) and notified (0x006290BD).
    pub fn uber_quest_alert(&mut self, resref: &str, name: &str, priority: i32) {
        self.uber.push_back(AlertView {
            quest_resref: resref.to_owned(),
            quest_name: name.to_owned(),
            amount: priority,
            ..AlertView::of(ALERT_QUEST)
        });
        self.notify_uber();
    }

    /// `PartyAlerts::HideUberAlert` (0x00629E50; `Party.HideUberAlert` through `CCParty::HandleMessage_HideUberAlertMessage`
    /// 0x0062F240): the head banner taken off and `UberAlerts` notified; a quest's (type 1) leaves the small alert in its
    /// place, `AddJournalAlert(QuestResRef, QuestName, completed = the plot in CompletedPlots, wasUber = 1)` (0x00629F0C to
    /// 0x00629F5A). Types 2 (codex) and 7 (ability) raise their own alerts there; Paragon makes no banner of those yet.
    pub fn hide_uber(&mut self, mode: GameMode, completed: impl Fn(&str) -> bool) {
        let Some(head) = self.uber.pop_front() else { return };
        if head.kind == ALERT_QUEST {
            let done = completed(&head.quest_resref);
            self.journal_alert(mode, &head.quest_resref, &head.quest_name, done, true);
        }
        self.notify_uber();
    }

    /// `Party.HideAlert <type>` (`RemoveByType` 0x00628970, from 0x0062F220): the first alert of the type goes, the list
    /// notified.
    pub fn hide(&mut self, kind: i32) {
        if let Some(at) = self.list.iter().position(|a| a.kind == kind) {
            self.list.remove(at);
            self.notify();
        }
    }

    /// `Notifications::AddApprovalChange` (0x006298F0; none for 0): the follower's one type 8 alert, if there is one, takes the
    /// amount added while it is still `New` (not yet played in: gone if the sum is 0), else, once the movie has played it
    /// (`New` 0), is made new again with this amount alone; else a new alert. The list is notified at the end of each way
    /// (0x00629A0F, 0x006299E6, 0x006299CE).
    pub fn approval(&mut self, follower: u32, name: String, amount: i32) {
        if amount == 0 {
            return;
        }
        match self
            .list
            .iter()
            .position(|a| a.kind == ALERT_APPROVAL && a.object == follower)
        {
            Some(at) => {
                let a = &mut self.list[at];
                if a.new {
                    let sum = a.amount.saturating_add(amount);
                    if sum == 0 {
                        self.list.remove(at);
                        self.notify();
                        return;
                    }
                    a.amount = sum;
                } else {
                    a.new = true;
                    a.amount = amount;
                }
            }
            None => self.list.push(AlertView {
                object: follower,
                name,
                amount,
                ..AlertView::of(ALERT_APPROVAL)
            }),
        }
        self.notify();
    }

    /// `Notifications::SetLevelUp` (0x00629770): a set mark joins the creatures' vector, and the one type 4 alert (made if none
    /// is, `New` true) takes the last as its `ObjectID`; a cleared one leaves it, the alert going with the last and else
    /// showing the new last. The list is notified where an alert is made or removed; a rewrite of the alert's ObjectID
    /// notifies through the field (the notice count here, as for a quest alert's rewrite).
    pub fn set_level_up(&mut self, creature: u32, set: bool) {
        if set {
            if !self.level_up.contains(&creature) {
                self.level_up.push(creature);
            }
            if !self.list.iter().any(|a| a.kind == ALERT_LEVEL_UP) {
                self.list.push(AlertView {
                    object: self.level_up.last().copied().unwrap_or(creature),
                    ..AlertView::of(ALERT_LEVEL_UP)
                });
                self.notify();
            }
        } else {
            self.level_up.retain(|c| *c != creature);
            match self.level_up.last().copied() {
                None => self.hide(ALERT_LEVEL_UP),
                Some(last) => {
                    if let Some(a) = self.list.iter_mut().find(|a| a.kind == ALERT_LEVEL_UP) {
                        a.object = last;
                        self.notify();
                    }
                }
            }
        }
    }

    /// The items-received alert: one at a time, the movie showing it until it has played it in.
    fn items_received(&mut self) {
        if !self.list.iter().any(|a| a.kind == ALERT_ITEMS_RECEIVED) {
            self.list.push(AlertView {
                object: 0,
                ..AlertView::of(ALERT_ITEMS_RECEIVED)
            });
            self.notify();
        }
    }
}

/// What the tree answers below `Party.Approval`, `Party.Alerts` and `Party.UberAlerts`.
pub fn get(approvals: &[ApprovalView], alerts: &Alerts, rest: &[&str]) -> Option<String> {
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
        // The notice count first: a rewrite in place changes no field the list shows (paragon-alert.md, "What Paragon lacks" 3).
        ["Alerts"] => Some(format!(
            "{}|{}",
            alerts.notified,
            alerts
                .list
                .iter()
                .map(|a| format!("{}:{}:{}", a.kind, a.object, a.amount))
                .collect::<Vec<_>>()
                .join(",")
        )),
        ["UberAlerts"] => Some(format!("{}|{}", alerts.uber_notified, alerts.uber.len())),
        ["Alerts", n, tail @ ..] => alerts.list.get(n.parse::<usize>().ok()?)?.field(tail),
        ["UberAlerts", n, tail @ ..] => alerts.uber.get(n.parse::<usize>().ok()?)?.field(tail),
        _ => None,
    }
}

/// The movie's write of an alert's `.New` (`Party.Alerts.<n>.New`, `Party.UberAlerts.<n>.New`), kept on the alert rather
/// than by its path (the list moves under it): whether the path was one. Not a notice: no digest changes.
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
    let alert = n.parse::<usize>().ok().and_then(|n| {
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

/// Each frame: the approval records as the world holds them, and the notices the scripts queued taken into the alerts.
pub fn refresh(mut world: ResMut<ScriptWorld>, tree: Res<SharedTree>, talks: Res<Talks>, install: Res<Install>) {
    let notices = paragon_script::take_approval_notices(&mut world.0);
    let items_received = paragon_script::take_items_alert(&mut world.0);
    let level_ups = paragon_script::take_level_up_notices(&mut world.0);
    // SetPlotFlag's quest alerts and banners (paragon-script `journal_flag`), in the order raised.
    let quest_notices = std::mem::take(&mut world.0.interface.quest_notices);
    let quest_banners = std::mem::take(&mut world.0.interface.quest_banners);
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
        tree.alerts.approval(follower, name(follower), amount);
    }
    if items_received {
        tree.alerts.items_received();
    }
    for (creature, set) in level_ups {
        tree.alerts.set_level_up(creature, set);
    }
    // The mark's alert names its creature (`.ObjectID.Name`).
    if let Some(a) = tree.alerts.list.iter_mut().find(|a| a.kind == ALERT_LEVEL_UP) {
        a.name = name(a.object);
    }
    // AddJournalAlert's mode test (0x00629CAE) is made here, when the host takes the notice, not when SetPlotFlag raised it
    // (inferred, #169: the same frame's mode; a load's change of mode between the two is not seen).
    let mode = w.interface.game_mode;
    for n in quest_notices {
        info!(
            "gui: quest {} {} ({})",
            if n.completed { "completed" } else { "updated" },
            n.resref,
            n.name
        );
        tree.alerts.journal_alert(mode, &n.resref, &n.name, n.completed, false);
    }
    for b in quest_banners {
        info!("gui: new quest {} ({}, priority {})", b.resref, b.name, b.priority);
        tree.alerts.uber_quest_alert(&b.resref, &b.name, b.priority);
    }
}

/// `Party.HideUberAlert`: the banner played (`UberNotificationArea.ClearHeadAlert`) taken off, a quest's small alert in its
/// place (`Alerts::hide_uber`); `Journal::IsInCompletedPlots` (0x006EBBF0) asked of the world's journal.
pub fn hide_uber(alerts: &mut Alerts, world: &paragon_script::World) {
    let journal = &world.journal;
    alerts.hide_uber(world.interface.game_mode, |resref| {
        journal.completed.iter().any(|e| e.resref.eq_ignore_ascii_case(resref))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_merge_and_alerts_read() {
        let mut alerts = Alerts::default();
        alerts.approval(7, "Alistair".into(), 5);
        alerts.approval(9, "Leliana".into(), -2);
        alerts.approval(7, "Alistair".into(), 3);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "IntegerArg"]).as_deref(), Some("8"));
        assert_eq!(
            get(&[], &alerts, &["Alerts", "0", "ObjectID", "Name"]).as_deref(),
            Some("Alistair")
        );
        assert_eq!(get(&[], &alerts, &["Alerts", "1", "Type"]).as_deref(), Some("8"));
        assert!(set(&mut alerts, "Party.Alerts.1.New", "0"));
        assert_eq!(get(&[], &alerts, &["Alerts", "1", "New"]).as_deref(), Some("0"));
        assert!(!set(&mut alerts, "Party.QuickbarExpandValue", "0"));
        // Played in (New 0): made new again with this amount alone; still new: the sum, gone at 0.
        alerts.approval(9, "Leliana".into(), 2);
        assert_eq!(get(&[], &alerts, &["Alerts", "1", "IntegerArg"]).as_deref(), Some("2"));
        alerts.approval(9, "Leliana".into(), -2);
        assert_eq!(alerts.list.len(), 1);
        assert!(set(&mut alerts, "Party.Alerts.0.New", "0"));
        alerts.approval(7, "Alistair".into(), -1);
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "IntegerArg"]).as_deref(), Some("-1"));
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "New"]).as_deref(), Some("1"));
        alerts.hide(ALERT_APPROVAL);
        assert!(alerts.list.is_empty());
    }

    /// SetLevelUp (0x00629770): one type 4 alert for all the marks, naming the last set; it goes with the last mark.
    #[test]
    fn level_up_marks_share_one_alert() {
        let mut alerts = Alerts::default();
        alerts.set_level_up(5, true);
        alerts.set_level_up(6, true);
        assert_eq!(alerts.list.len(), 1);
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "ObjectID"]).as_deref(), Some("5"));
        alerts.set_level_up(5, false);
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "ObjectID"]).as_deref(), Some("6"));
        alerts.set_level_up(6, false);
        assert!(alerts.list.is_empty());
    }

    #[test]
    fn approval_records_read() {
        let a = [ApprovalView {
            id: 12,
            approval: -4,
            description: "Neutral".into(),
        }];
        let none = Alerts::default();
        assert_eq!(get(&a, &none, &["Approval"]).as_deref(), Some("12:-4"));
        assert_eq!(get(&a, &none, &["Approval", "0", "ObjectID"]).as_deref(), Some("12"));
        assert_eq!(get(&a, &none, &["Approval", "0", "Approval"]).as_deref(), Some("-4"));
        assert_eq!(get(&a, &none, &["Approval", "0", "Desc"]).as_deref(), Some("Neutral"));
        assert_eq!(get(&a, &none, &["Approval", "1", "Desc"]), None);
    }

    /// AddJournalAlert in the loading mode (0x00629CAE) makes nothing and notifies nothing.
    #[test]
    fn a_quest_alert_in_the_loading_mode_is_dropped() {
        let mut alerts = Alerts::default();
        let before = get(&[], &alerts, &["Alerts"]);
        alerts.journal_alert(GameMode::Loading, "q", "Quest", false, false);
        assert!(alerts.list.is_empty());
        assert_eq!(get(&[], &alerts, &["Alerts"]), before);
        alerts.journal_alert(GameMode::Explore, "q", "Quest", false, false);
        assert_eq!(alerts.list.len(), 1);
    }

    /// One alert of type 1, rewritten in place (GetOrCreateByType 0x00629B90, SetQuest 0x00627D50): `New` only from the
    /// record's making, the digest changed by each rewrite even when the fields are the same.
    #[test]
    fn a_second_quest_alert_rewrites_the_first_in_place() {
        let mut alerts = Alerts::default();
        alerts.approval(7, "Alistair".into(), 2);
        alerts.journal_alert(GameMode::Explore, "q1", "First", false, false);
        let path = |f: &'static str| ["Alerts", "1", f];
        assert_eq!(get(&[], &alerts, &path("Type")).as_deref(), Some("1"));
        assert_eq!(get(&[], &alerts, &path("New")).as_deref(), Some("1"));
        assert_eq!(get(&[], &alerts, &path("QuestResRef")).as_deref(), Some("q1"));
        assert_eq!(get(&[], &alerts, &path("QuestName")).as_deref(), Some("First"));
        assert_eq!(get(&[], &alerts, &path("QuestCompleted")).as_deref(), Some("0"));
        assert_eq!(get(&[], &alerts, &path("WasUber")).as_deref(), Some("0"));
        assert_eq!(get(&[], &alerts, &path("ObjectID")).as_deref(), Some("4294967295"));
        // The movie plays it in; its write is no notice.
        let digest = get(&[], &alerts, &["Alerts"]);
        assert!(set(&mut alerts, "Party.Alerts.1.New", "0"));
        assert_eq!(get(&[], &alerts, &["Alerts"]), digest);
        // The same quest again: the same fields, a new notice, still not new.
        alerts.journal_alert(GameMode::Explore, "q1", "First", false, false);
        assert_ne!(get(&[], &alerts, &["Alerts"]), digest);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(get(&[], &alerts, &path("New")).as_deref(), Some("0"));
        // Another quest completed: the same record.
        alerts.journal_alert(GameMode::Explore, "q2", "Second", true, false);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(get(&[], &alerts, &path("QuestResRef")).as_deref(), Some("q2"));
        assert_eq!(get(&[], &alerts, &path("QuestCompleted")).as_deref(), Some("1"));
        // Faded out: gone; the next is a new record again.
        alerts.hide(ALERT_QUEST);
        assert_eq!(alerts.list.len(), 1);
        alerts.journal_alert(GameMode::Explore, "q3", "Third", false, false);
        assert_eq!(get(&[], &alerts, &path("New")).as_deref(), Some("1"));
    }

    /// The banners queue in order (AddUberQuestAlert 0x00628FE0, no dedup, no mode test); HideUberAlert (0x00629E50) pops
    /// the head and leaves the small alert, silent (WasUber 1), completed as the journal has it.
    #[test]
    fn a_banner_ends_in_the_small_alert() {
        let mut alerts = Alerts::default();
        alerts.uber_quest_alert("q1", "First", 0);
        alerts.uber_quest_alert("q1", "First", 0);
        alerts.uber_quest_alert("q2", "Second", 1);
        assert_eq!(alerts.uber.len(), 3);
        let head = |f: &'static str| ["UberAlerts", "0", f];
        assert_eq!(get(&[], &alerts, &head("Type")).as_deref(), Some("1"));
        assert_eq!(get(&[], &alerts, &head("New")).as_deref(), Some("1"));
        assert_eq!(get(&[], &alerts, &head("QuestName")).as_deref(), Some("First"));
        assert_eq!(get(&[], &alerts, &head("IntegerArg")).as_deref(), Some("0"));
        assert_eq!(get(&[], &alerts, &head("CustomText")).as_deref(), Some(""));
        assert_eq!(get(&[], &alerts, &head("CustomIcon")).as_deref(), Some(""));
        let digest = get(&[], &alerts, &["UberAlerts"]);
        assert!(set(&mut alerts, "Party.UberAlerts.0.New", "0"));
        assert_eq!(get(&[], &alerts, &["UberAlerts"]), digest);
        assert!(!alerts.uber[0].new);
        // The first played: the second, the same quest, is the head and new; the small alert says "updated".
        alerts.hide_uber(GameMode::Explore, |_| false);
        assert_ne!(get(&[], &alerts, &["UberAlerts"]), digest);
        assert_eq!(alerts.uber.len(), 2);
        assert!(alerts.uber[0].new);
        let small = &alerts.list[0];
        assert_eq!((small.kind, small.quest_resref.as_str()), (ALERT_QUEST, "q1"));
        assert!(small.was_uber && !small.quest_completed && small.new);
        alerts.hide_uber(GameMode::Explore, |_| false);
        // A plot completed meanwhile says "completed"; the small alert is the same record.
        alerts.hide_uber(GameMode::Explore, |r| r == "q2");
        assert!(alerts.uber.is_empty());
        assert_eq!(alerts.list.len(), 1);
        assert_eq!(alerts.list[0].quest_resref, "q2");
        assert!(alerts.list[0].quest_completed);
        // An empty queue: nothing.
        let digest = get(&[], &alerts, &["UberAlerts"]);
        alerts.hide_uber(GameMode::Explore, |_| false);
        assert_eq!(get(&[], &alerts, &["UberAlerts"]), digest);
        // In the loading mode the banner still goes, with no small alert.
        alerts.hide(ALERT_QUEST);
        alerts.uber_quest_alert("q4", "Fourth", 0);
        alerts.hide_uber(GameMode::Loading, |_| false);
        assert!(alerts.uber.is_empty() && alerts.list.is_empty());
    }
}
