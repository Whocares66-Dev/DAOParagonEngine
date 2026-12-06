//! Gifts and approval in the game's interface: the party's approval records and alerts as the movies read them
//! (`Party.Approval`, `Party.Alerts`, `Party.UberAlerts`). Moved from the app's ui/approval.rs (#392); what was taken
//! from where is in that file's head (inventory.gfx's and notifications.gfx's ActionScript; `Notifications`
//! party+0x330, 0x006298F0 and its neighbours).

use crate::gui::GameMode;
use std::collections::VecDeque;

/// The alert type of a quest's update or completion, and of the new-quest banner (Alert.as's ALERT_QUEST).
const ALERT_QUEST: i32 = 1;

/// The alert type of a codex entry's update and of its banner (`AddCodexAlert` 0x00629D00, `AddUberCodexAlert`
/// 0x006290E0).
const ALERT_CODEX: i32 = 2;

/// The alert type of an approval change (Alert.as's ALERT_APPROVAL).
pub const ALERT_APPROVAL: i32 = 8;

/// The alert type of a level-up mark (`Notifications::SetLevelUp` 0x00629770: `FindByType(4)`).
pub const ALERT_LEVEL_UP: i32 = 4;

/// The alert type of items received (Alert.as's 3: notifications.gfx shows LOC_ITEMS_RECEIVED itself), raised as the
/// add-ins' list scripts hand their items over (DAOLib dev/LOAD_EVENTS.md "The add-ins' list scripts (PRCSCR)").
const ALERT_ITEMS_RECEIVED: i32 = 3;

/// The alert types the other `Notifications::Add*` functions make (the type is the Alert's first member, +0x58): 0 the
/// screenshot's (`AddScreenshotAlert` 0x00629C20), 5 money (`AddMoney` 0x00629690), 6 a tactics slot gained
/// (`AddTacticsSlotAlert` 0x00629870), 7 an ability learned (`AddAbilityAlert` 0x00629DC0, `AddUberAbilityAlert`
/// 0x006291C0), 9 an offer (`AddOfferAlert` 0x00629AB0), 12 the connection lost (`AddConnectionLostAlert` 0x00629B20).
const ALERT_SCREENSHOT: i32 = 0;
const ALERT_MONEY: i32 = 5;
const ALERT_TACTICS_SLOT: i32 = 6;
const ALERT_ABILITY: i32 = 7;
pub const ALERT_OFFER: i32 = 9;
pub const ALERT_CONNECTION_LOST: i32 = 12;
/// 10 an area unlocked (`ShowAreaUnlockedNotification`), 11 a specialization unlocked (`ShowSpecUnlockedNotification`).
pub const ALERT_AREA_UNLOCKED: i32 = 10;
pub const ALERT_SPEC_UNLOCKED: i32 = 11;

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
    /// `.CustomText` (+0x100), `.CustomIcon` (+0x128) and `.Portrait` (+0x78): an ability banner's name, icon and the
    /// creature's portrait.
    pub custom_text: String,
    pub custom_icon: String,
    /// An ability banner's ability's `AbilityType` (its GUI record's +0x68, `GuiAbilityRecords::Find` 0x0062C730 at
    /// 0x0062CAF8, the first column it reads): what the small alert it ends in is given (`AddAbilityAlert` 0x00629DC0
    /// at 0x00629E01).
    pub ability_type: i32,
    pub portrait: String,
}

impl AlertView {
    /// A new record of a type, as `Alert::Alert` (0x00627DD0) leaves it: `New` true, `ObjectID` 0xFFFFFFFF, the rest
    /// empty.
    pub fn of(kind: i32) -> Self {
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
            ["CustomText"] => self.custom_text.clone(),
            ["CustomIcon"] => self.custom_icon.clone(),
            ["Portrait"] => self.portrait.clone(),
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
    /// The creatures whose level-up mark is set, in the order set (the container's vector at +0xC); the type 4 alert
    /// shows the last.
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

    /// `Notifications::GetOrCreateByType` (0x00629B90): the first alert of the type in `Alerts` (`FindByType`
    /// 0x00628500), left as it is; else a new one of the type (`New` true, as `Alert::Alert` 0x00627DD0 makes it)
    /// appended (0x00629BD5). The list is not notified here: each caller notifies once it has written the alert.
    fn get_or_create_by_type(&mut self, kind: i32) -> &mut AlertView {
        let at = match self.list.iter().position(|a| a.kind == kind) {
            Some(at) => at,
            None => {
                self.list.push(AlertView::of(kind));
                self.list.len() - 1
            }
        };
        &mut self.list[at]
    }

    /// `PartyAlerts::AddJournalAlert` (0x00629CA0): nothing in the loading mode (GM_LOADING 9, 0x00629CAE); else the
    /// party's one alert of type 1 (`GetOrCreateByType(1)` 0x00629B90: the first found, else a new one appended, `New`
    /// true only then), rewritten in place by `Alert::SetQuest` (0x00627D50, called at 0x00629CD4) and `WasUber`
    /// (0x00629CED), and the list notified (0x00629CF8).
    pub fn journal_alert(&mut self, mode: GameMode, resref: &str, name: &str, completed: bool, was_uber: bool) {
        if mode == GameMode::Loading {
            return;
        }
        let a = self.get_or_create_by_type(ALERT_QUEST);
        a.quest_resref = resref.to_owned();
        a.quest_name = name.to_owned();
        a.quest_completed = completed;
        a.was_uber = was_uber;
        self.notify();
    }

    /// `PartyAlerts::AddUberQuestAlert` (0x00628FE0): a new record (not pooled, not deduplicated, no mode test) of type
    /// 1 with the quest, `QuestCompleted` 0 (0x00629083) and `IntegerArg` the priority (0x0062909B), appended to
    /// `UberAlerts` (0x006290B1) and notified (0x006290BD).
    pub fn uber_quest_alert(&mut self, resref: &str, name: &str, priority: i32) {
        self.uber.push_back(AlertView {
            quest_resref: resref.to_owned(),
            quest_name: name.to_owned(),
            amount: priority,
            ..AlertView::of(ALERT_QUEST)
        });
        self.notify_uber();
    }

    /// `Notifications::AddCodexAlert` (0x00629D00): nothing in the loading mode (9); else the party's one alert of type
    /// 2 (`GetOrCreateByType(2)`), given the entry's resref as its `QuestResRef` with an empty name and not completed
    /// (`Alert::SetQuest`), the flag in the member at +0x170 (`WasUber`, as `HideUberAlert` passes 1 there as it does
    /// to `AddJournalAlert`'s), and the list notified.
    pub fn codex_alert(&mut self, mode: GameMode, resref: &str, was_uber: bool) {
        if mode == GameMode::Loading {
            return;
        }
        let a = self.get_or_create_by_type(ALERT_CODEX);
        a.quest_resref = resref.to_owned();
        a.quest_name.clear();
        a.quest_completed = false;
        a.was_uber = was_uber;
        self.notify();
    }

    /// `Notifications::AddUberCodexAlert` (0x006290E0): a new record of type 2, the entry's resref (+0xA0) and its
    /// name's text (+0xC8), not completed (+0xF0 = 0), appended to `UberAlerts` and notified; no mode test.
    pub fn uber_codex_alert(&mut self, resref: &str, name: &str) {
        self.uber.push_back(AlertView {
            quest_resref: resref.to_owned(),
            quest_name: name.to_owned(),
            ..AlertView::of(ALERT_CODEX)
        });
        self.notify_uber();
    }

    /// `PartyAlerts::HideUberAlert` (0x00629E50; `Party.HideUberAlert` through
    /// `CCParty::HandleMessage_HideUberAlertMessage` 0x0062F240): the head banner taken off and `UberAlerts` notified;
    /// a quest's (type 1) leaves the small alert in its place, `AddJournalAlert(QuestResRef, QuestName, completed = the
    /// plot in CompletedPlots, wasUber = 1)` (0x00629F0C to 0x00629F5A); a codex entry's (type 2)
    /// `AddCodexAlert(QuestResRef, 1)`. Type 7 (an ability's) leaves the small alert too, `AddAbilityAlert(creature,
    /// ability, 1)` (0x00629DC0, at 0x00629EEE), from the banner's creature and ability (its `IntegerArg`); the GUI
    /// record is a lookup in the static abi_base table that the banner's own was (so present), and what the small alert
    /// is given as its `IntegerArg` is the record's +0x68, the ability's `AbilityType`, not its id.
    pub fn hide_uber_alert(&mut self, mode: GameMode, completed: impl Fn(&str) -> bool) {
        let Some(head) = self.uber.pop_front() else { return };
        if head.kind == ALERT_QUEST {
            let done = completed(&head.quest_resref);
            self.journal_alert(mode, &head.quest_resref, &head.quest_name, done, true);
        } else if head.kind == ALERT_CODEX {
            self.codex_alert(mode, &head.quest_resref, true);
        } else if head.kind == ALERT_ABILITY {
            self.add_ability_alert(head.object, Some(head.ability_type), true);
        }
        self.notify_uber();
    }

    /// `Party.HideAlert <type>` (`RemoveByType` 0x00628970, from 0x0062F220): the first alert of the type goes, the
    /// list notified.
    pub fn hide(&mut self, kind: i32) {
        if let Some(at) = self.list.iter().position(|a| a.kind == kind) {
            self.list.remove(at);
            self.notify();
        }
    }

    /// `Notifications::AddApprovalChange` (0x006298F0; none for 0): the follower's one type 8 alert, if there is one,
    /// takes the amount added while it is still `New` (not yet played in: a 32-bit `ADD`, 0x00629A4B; gone if the sum
    /// is 0), else, once the movie has played it (`New` 0), is made new again with this amount alone; else a new alert.
    /// The list is notified at the end of each way (0x00629A77, 0x00629A9E, 0x006299F1).
    pub fn add_approval_change(&mut self, follower: u32, name: String, amount: i32) {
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
                    let sum = a.amount.wrapping_add(amount);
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

    /// `Notifications::SetLevelUp` (0x00629770): a set mark joins the creatures' vector, and the one type 4 alert (made
    /// if none is, `New` true) takes the last as its `ObjectID`; a cleared one leaves it, the alert going with the last
    /// and else showing the new last. The list is notified where an alert is made or removed; a rewrite of the alert's
    /// ObjectID notifies through the field (the notice count here, as for a quest alert's rewrite).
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

    /// `Notifications::AddMoney` (0x00629690; the amount is its one argument): nothing in the loading mode; the party's
    /// one type 5 alert (made if none, the list notified as it is added, 0x006296EE), set `New` and its `IntegerArg` to
    /// the amount (it replaces the last, it does not add to it), and the list notified again (0x00629751).
    pub fn add_money(&mut self, mode: GameMode, amount: i32) {
        if mode == GameMode::Loading {
            return;
        }
        let at = match self.list.iter().position(|a| a.kind == ALERT_MONEY) {
            Some(at) => at,
            None => {
                self.list.push(AlertView::of(ALERT_MONEY));
                self.notify();
                self.list.len() - 1
            }
        };
        self.list[at].new = true;
        self.list[at].amount = amount;
        self.notify();
    }

    /// `Notifications::AddTacticsSlotAlert` (0x00629870, no mode test): only when there is no type 6 alert, a new one
    /// with the follower as its `ObjectID` and the number of tactics as its `IntegerArg`, the list notified.
    pub fn add_tactics_slot_alert(&mut self, follower: u32, tactics: i32) {
        if self.list.iter().any(|a| a.kind == ALERT_TACTICS_SLOT) {
            return;
        }
        self.list.push(AlertView {
            object: follower,
            amount: tactics,
            ..AlertView::of(ALERT_TACTICS_SLOT)
        });
        self.notify();
    }

    /// Part of `Notifications::AddOfferAlert`: `Notifications::AddOfferAlert` (0x00629AB0) and `AddConnectionLostAlert`
    /// (0x00629B20) are one rule over two types (9 and 12): nothing in the loading mode; a new alert of the type if the
    /// party has none, the list notified.
    pub fn add_plain_alert(&mut self, mode: GameMode, kind: i32) {
        if mode == GameMode::Loading || self.list.iter().any(|a| a.kind == kind) {
            return;
        }
        self.list.push(AlertView::of(kind));
        self.notify();
    }

    /// `Notifications::AddScreenshotAlert` (0x00629C20): nothing in the loading mode; the party's one type 0 alert
    /// (made if none, `GetOrCreateByType` 0x00629B90) given the text (+0x100), the icon (+0x128) and the flag (+0x170,
    /// `WasUber`), the list notified once.
    pub fn add_screenshot_alert(&mut self, mode: GameMode, text: &str, icon: &str, flag: bool) {
        if mode == GameMode::Loading {
            return;
        }
        let a = self.get_or_create_by_type(ALERT_SCREENSHOT);
        a.custom_text = text.to_owned();
        a.custom_icon = icon.to_owned();
        a.was_uber = flag;
        self.notify();
    }

    /// `Notifications::AddAbilityAlert` (0x00629DC0; creature, ability, flag; no mode test): the ability's
    /// `GuiAbilityRecords` record (0x0062C730) must exist and its category (+0x1B8) not be 12 (`record` is None
    /// otherwise, and nothing happens); the party's one type 7 alert (made if none) is given the record's +0x68 value
    /// as `IntegerArg`, the creature as `ObjectID` and the flag as `WasUber`, and the list notified.
    fn add_ability_alert(&mut self, creature: u32, record: Option<i32>, flag: bool) {
        let Some(value) = record else { return };
        let a = self.get_or_create_by_type(ALERT_ABILITY);
        a.amount = value;
        a.object = creature;
        a.was_uber = flag;
        self.notify();
    }

    /// `Notifications::AddUberAbilityAlert` (0x006291C0; creature, an unused second argument, ability; no mode test):
    /// with the ability's record present and its category not 12 (the caller's test, as in `Alerts::ability`), a new
    /// type 7 alert at the end of `UberAlerts` (+0x84): `ObjectID` the creature, `IntegerArg` the ability's id,
    /// `Portrait` the creature's portrait (its +0x4C0 string, if the creature exists), `CustomText` the ability's name
    /// and `CustomIcon` its icon; the uber list notified.
    pub fn add_uber_ability_alert(
        &mut self,
        creature: u32,
        ability: i32,
        ability_type: i32,
        portrait: Option<&str>,
        name: &str,
        icon: &str,
    ) {
        self.uber.push_back(AlertView {
            object: creature,
            amount: ability,
            ability_type,
            portrait: portrait.unwrap_or_default().to_owned(),
            custom_text: name.to_owned(),
            custom_icon: icon.to_owned(),
            ..AlertView::of(ALERT_ABILITY)
        });
        self.notify_uber();
    }

    /// A new alert of a type with a custom text and icon at the end of `UberAlerts` (+0x84), the uber list notified:
    /// the unlocked specialization's (type 11, `ForScript_ShowSpecUnlockedNotification` 0x00628E10) and area's (type
    /// 10, `ForScript_ShowAreaUnlockedNotification` 0x00629360), `CustomText` (+0x100) and `CustomIcon` (+0x128) set.
    pub fn uber_notification(&mut self, kind: i32, text: &str, icon: &str) {
        self.uber.push_back(AlertView {
            custom_text: text.to_owned(),
            custom_icon: icon.to_owned(),
            ..AlertView::of(kind)
        });
        self.notify_uber();
    }

    /// `Notifications::AddItemsReceived` (0x00629620): only when there is no type 3 alert (`FindByType(3)` 0x00628500),
    /// a new one with its type set and nothing else (`ObjectID` left 0xFFFFFFFF as `Alert::Alert` makes it), the list
    /// notified (its slot 0x24, 0x0062967E). Its loading-mode test (GM_LOADING 9, 0x0062962F) is made where the add
    /// raises it (`add_item`, [`crate::gui::ItemsReceived`] told), in the mode of the add.
    pub fn add_items_received(&mut self) {
        if !self.list.iter().any(|a| a.kind == ALERT_ITEMS_RECEIVED) {
            self.list.push(AlertView::of(ALERT_ITEMS_RECEIVED));
            self.notify();
        }
    }
}

/// What the tree answers below `Party.Approval`, `Party.Alerts` and `Party.UberAlerts`.
pub fn get(approvals: &[ApprovalView], alerts: &Alerts, rest: &[&str]) -> Option<String> {
    match rest {
        // The lists' notices: their digests (an observer is told when one changes; an alert's `.New` is not in it, so
        // the movie's own write does not rebuild the list).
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
        // The notice count first: a rewrite in place changes no field the list shows (paragon-alert.md, "What Paragon
        // lacks" 3).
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a creature's id.
    const CREATURE: u32 = 3;
    /// Fixture: an ability's id.
    const ABILITY: i32 = 101;
    /// Fixture: that ability's AbilityType.
    const ABILITY_TYPE: i32 = 2;

    /// A list holding one new record of a type, read as the movie reads `Party.Alerts.0.<member>`.
    fn new_record(kind: i32) -> Alerts {
        let mut alerts = Alerts::default();
        alerts.list.push(AlertView::of(kind));
        alerts
    }

    /// Asserts that record `n` of `list` ("Alerts" or "UberAlerts") reads every member as `Alert::Alert` (0x00627DD0)
    /// leaves it (New 1, ObjectID 0xFFFFFFFF, the numbers and flags 0, the strings empty) but the `except` members.
    fn assert_fresh_but(alerts: &Alerts, list: &str, n: &str, except: &[&str]) {
        let fresh = [
            ("New", "1"),
            ("ObjectID", "4294967295"),
            ("IntegerArg", "0"),
            ("WasUber", "0"),
            ("QuestCompleted", "0"),
            ("Portrait", ""),
            ("QuestResRef", ""),
            ("QuestName", ""),
            ("CustomText", ""),
            ("CustomIcon", ""),
        ];
        for (field, value) in fresh {
            if !except.contains(&field) {
                assert_eq!(
                    get(&[], alerts, &[list, n, field]).as_deref(),
                    Some(value),
                    "{list}.{n}.{field}"
                );
            }
        }
    }

    #[test]
    fn notices_merge_and_alerts_read() {
        let mut alerts = Alerts::default();
        alerts.add_approval_change(7, "Alistair".into(), 5);
        alerts.add_approval_change(9, "Leliana".into(), -2);
        alerts.add_approval_change(7, "Alistair".into(), 3);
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
        alerts.add_approval_change(9, "Leliana".into(), 2);
        assert_eq!(get(&[], &alerts, &["Alerts", "1", "IntegerArg"]).as_deref(), Some("2"));
        alerts.add_approval_change(9, "Leliana".into(), -2);
        assert_eq!(alerts.list.len(), 1);
        assert!(set(&mut alerts, "Party.Alerts.0.New", "0"));
        alerts.add_approval_change(7, "Alistair".into(), -1);
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "IntegerArg"]).as_deref(), Some("-1"));
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "New"]).as_deref(), Some("1"));
        alerts.hide(ALERT_APPROVAL);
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

    /// SetLevelUp 0x00629770: one type 4 alert for all the marks, naming the last set; it goes with the last mark. A
    /// set mark joins the vector only when the creature is not in it (VectorIndexOf at 0x0062978A). With no type 4
    /// alert, a new one (New true) naming the last creature is appended and the list notified once (0x006297B8 to
    /// 0x00629802); with one already there, a set mark leaves it as it is, unnotified (JNZ 0x006297AC).
    #[test]
    fn set_level_up_0x00629770_set_marks_share_one_alert() {
        let mut alerts = Alerts::default();
        alerts.list.push(AlertView::of(ALERT_MONEY));
        let notified = alerts.notified;
        alerts.set_level_up(5, true);
        assert_eq!(alerts.list.len(), 2);
        let a = &alerts.list[1];
        assert_eq!((a.kind, a.new, a.object), (ALERT_LEVEL_UP, true, 5));
        assert_eq!(alerts.notified, notified + 1);
        alerts.set_level_up(6, true);
        alerts.set_level_up(5, true);
        assert_eq!(alerts.level_up, [5, 6]);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(alerts.notified, notified + 1);
        assert_eq!(get(&[], &alerts, &["Alerts", "1", "ObjectID"]).as_deref(), Some("5"));
        alerts.set_level_up(5, false);
        assert_eq!(get(&[], &alerts, &["Alerts", "1", "ObjectID"]).as_deref(), Some("6"));
        alerts.set_level_up(6, false);
        assert_eq!(alerts.list.len(), 1);
    }

    /// SetLevelUp 0x00629770: a cleared mark goes by `VectorRemoveValue` (0x004E9640, `std::remove` then `erase`):
    /// every copy of it, the rest in their order. With marks left, the first type 4 alert takes the new last creature
    /// (0x00629828 to 0x00629859), the list keeping its length, also for a creature never marked (the removal at
    /// 0x00629814 is no test; 0x00629828 follows it); with marks left and no type 4 alert, no alert is touched (JZ
    /// 0x00629832).
    #[test]
    fn set_level_up_0x00629770_clear_removes_the_marks_and_shows_the_last() {
        let mut alerts = Alerts {
            level_up: vec![5, 6, 5, 7],
            ..Default::default()
        };
        alerts.set_level_up(5, false);
        assert_eq!(alerts.level_up, [6, 7]);

        let mut alerts = Alerts::default();
        for creature in [5, 6, 7] {
            alerts.set_level_up(creature, true);
        }
        alerts.set_level_up(7, false);
        assert_eq!(alerts.list.len(), 1);
        assert_eq!((alerts.list[0].kind, alerts.list[0].object), (ALERT_LEVEL_UP, 6));

        let mut alerts = Alerts::default();
        alerts.set_level_up(5, true);
        alerts.set_level_up(6, true);
        assert_eq!(alerts.list[0].object, 5);
        alerts.set_level_up(9, false);
        assert_eq!(alerts.level_up, [5, 6]);
        assert_eq!(alerts.list[0].object, 6);

        let mut alerts = Alerts {
            level_up: vec![5, 6],
            ..Default::default()
        };
        alerts.list.push(AlertView::of(ALERT_MONEY));
        let notified = alerts.notified;
        alerts.set_level_up(6, false);
        assert_eq!(alerts.level_up, [5]);
        assert_eq!(alerts.list.len(), 1);
        assert_eq!((alerts.list[0].kind, alerts.list[0].object), (ALERT_MONEY, u32::MAX));
        assert_eq!(alerts.notified, notified);
    }

    /// `AddJournalAlert` 0x00629CA0 in the loading mode (0x00629CAE) makes nothing and notifies nothing. With no type 1
    /// alert, `GetOrCreateByType` appends a new record (push_back at 0x00629BD5) after the others, which are left as
    /// they were, and `Alert::Alert` leaves `New` set and `ObjectID` 0xFFFFFFFF. The first type 1 alert found
    /// (`FindByType` 0x00628500) is the one rewritten: no record is added, any later one is left alone, and its `New`
    /// stays as the movie left it.
    #[test]
    fn journal_alert_0x00629ca0_appends_a_quest_record_or_rewrites_the_first() {
        let mut alerts = Alerts::default();
        let before = get(&[], &alerts, &["Alerts"]);
        alerts.journal_alert(GameMode::Loading, "q", "Quest", false, false);
        assert!(alerts.list.is_empty());
        assert_eq!(get(&[], &alerts, &["Alerts"]), before);
        alerts.add_approval_change(7, "Alistair".into(), 2);
        let approval = alerts.list[0].clone();
        alerts.journal_alert(GameMode::Explore, "q1", "First", false, false);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(alerts.list[0], approval);
        let a = &alerts.list[1];
        assert_eq!((a.kind, a.new, a.object), (ALERT_QUEST, true, u32::MAX));

        let mut alerts = Alerts::default();
        alerts.list.push(AlertView {
            new: false,
            quest_resref: "old1".into(),
            ..AlertView::of(ALERT_QUEST)
        });
        alerts.list.push(AlertView {
            quest_resref: "old2".into(),
            ..AlertView::of(ALERT_QUEST)
        });
        alerts.journal_alert(GameMode::Explore, "q", "Quest", true, false);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(alerts.list[0].quest_resref, "q");
        assert!(!alerts.list[0].new);
        assert_eq!(alerts.list[1].quest_resref, "old2");
    }

    /// `Alert::SetQuest` 0x00627D50, called at 0x00629CD4: `QuestResRef` (+0xA0, 0x00627D67) becomes the resref passed
    /// and `QuestName` (+0xC8, 0x00627D7D) the name passed, an empty one included, each replacing what it held;
    /// `QuestCompleted` (+0xF0, 0x00627D93) becomes the flag passed, either way.
    #[test]
    fn set_quest_0x00627d50_writes_resref_name_and_completed_over_the_old() {
        let mut alerts = Alerts::default();
        alerts.journal_alert(GameMode::Explore, "q1", "First", false, false);
        assert_eq!(alerts.list[0].quest_resref, "q1");
        assert_eq!(alerts.list[0].quest_name, "First");
        assert!(!alerts.list[0].quest_completed);
        alerts.journal_alert(GameMode::Explore, "q2", "Second", true, false);
        assert_eq!(
            get(&[], &alerts, &["Alerts", "0", "QuestResRef"]).as_deref(),
            Some("q2")
        );
        assert_eq!(alerts.list[0].quest_name, "Second");
        assert_eq!(
            get(&[], &alerts, &["Alerts", "0", "QuestCompleted"]).as_deref(),
            Some("1")
        );
        alerts.journal_alert(GameMode::Explore, "q2", "", false, false);
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "QuestName"]).as_deref(), Some(""));
        assert!(!alerts.list[0].quest_completed);
    }

    /// `AddJournalAlert` 0x00629CED: the fourth argument is written to `WasUber` (+0x170) on every call.
    /// `HideUberAlert`'s 1 is cleared again by `SetPlotFlag`'s 0 (0x007600A0). 0x00629CF8: `Alerts` is notified once
    /// per call outside the loading mode, whether the record is new or rewritten with the same fields, and not at all
    /// in the loading mode (0x00629CB1). `UberAlerts` is not notified.
    #[test]
    fn journal_alert_0x00629ca0_writes_was_uber_and_notifies_once_per_call() {
        let mut alerts = Alerts::default();
        alerts.journal_alert(GameMode::Loading, "q", "Quest", false, false);
        assert_eq!(alerts.notified, 0);
        alerts.journal_alert(GameMode::Explore, "q", "Quest", false, true);
        assert!(alerts.list[0].was_uber);
        assert_eq!(alerts.notified, 1);
        alerts.journal_alert(GameMode::Explore, "q", "Quest", false, false);
        assert!(!alerts.list[0].was_uber);
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "WasUber"]).as_deref(), Some("0"));
        assert_eq!(alerts.notified, 2);
        assert_eq!(alerts.uber_notified, 0);
    }

    /// One alert of type 1, rewritten in place (GetOrCreateByType 0x00629B90, SetQuest 0x00627D50): `New` only from the
    /// record's making, the digest changed by each rewrite even when the fields are the same.
    #[test]
    fn a_second_quest_alert_rewrites_the_first_in_place() {
        let mut alerts = Alerts::default();
        alerts.add_approval_change(7, "Alistair".into(), 2);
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

    /// `AddCodexAlert` 0x00629D00 in the loading mode (`CMP EAX,9 / JZ` at 0x00629D32): no record made or rewritten,
    /// and `Alerts` not notified. With no type 2 alert, `GetOrCreateByType(2)` (0x00629D3B) appends a new record, `New`
    /// set and `ObjectID` 0xFFFFFFFF as `Alert::Alert` leaves them, after the others. The first type 2 alert is
    /// rewritten in place: no record added, a later one left alone, and the members it does not write (`New`,
    /// `ObjectID`, `IntegerArg`) kept.
    #[test]
    fn add_codex_alert_0x00629d00_does_nothing_while_loading_else_appends_or_rewrites_the_first() {
        let mut alerts = Alerts::default();
        alerts.codex_alert(GameMode::Loading, "cod_a", true);
        assert!(alerts.list.is_empty());
        assert_eq!(alerts.notified, 0);
        alerts.journal_alert(GameMode::Explore, "q", "Quest", false, false);
        alerts.codex_alert(GameMode::Explore, "cod_a", false);
        assert_eq!(alerts.list.len(), 2);
        let a = &alerts.list[1];
        assert_eq!((a.kind, a.new, a.object), (ALERT_CODEX, true, u32::MAX));
        let (before, notified) = (alerts.list.clone(), alerts.notified);
        alerts.codex_alert(GameMode::Loading, "cod_b", true);
        assert_eq!(alerts.list, before);
        assert_eq!(alerts.notified, notified);

        let mut alerts = Alerts::default();
        alerts.list.push(AlertView {
            new: false,
            object: 4,
            amount: 6,
            quest_resref: "old1".into(),
            ..AlertView::of(ALERT_CODEX)
        });
        alerts.list.push(AlertView {
            quest_resref: "old2".into(),
            ..AlertView::of(ALERT_CODEX)
        });
        alerts.codex_alert(GameMode::Explore, "cod_a", false);
        assert_eq!(alerts.list.len(), 2);
        let a = &alerts.list[0];
        assert_eq!(
            (a.quest_resref.as_str(), a.new, a.object, a.amount),
            ("cod_a", false, 4, 6)
        );
        assert_eq!(alerts.list[1].quest_resref, "old2");
    }

    /// `AddCodexAlert` 0x00629D00 calls `Alert::SetQuest` 0x00627D50 with the entry (0x00629D6A: `QuestResRef` becomes
    /// the entry passed), an empty wstring as the name (0x00629D4F) and 0 as completed (`PUSH 0` at 0x00629D58): a
    /// record that held a name and a completed flag has both cleared, its resref replaced. It writes its flag to
    /// `WasUber` (+0x170, slot +0x54 at 0x00629D94), either way.
    #[test]
    fn add_codex_alert_0x00629d00_writes_the_entry_clears_name_and_completed_and_writes_was_uber() {
        let mut alerts = Alerts::default();
        alerts.codex_alert(GameMode::Explore, "cod_a", false);
        assert_eq!(alerts.list[0].quest_resref, "cod_a");
        alerts.list[0].quest_name = "Ants".into();
        alerts.list[0].quest_completed = true;
        alerts.codex_alert(GameMode::Explore, "cod_b", false);
        let a = &alerts.list[0];
        assert_eq!(
            (
                a.kind,
                a.quest_resref.as_str(),
                a.quest_name.as_str(),
                a.quest_completed
            ),
            (ALERT_CODEX, "cod_b", "", false)
        );
        let read = |alerts: &Alerts, f: &str| get(&[], alerts, &["Alerts", "0", f]);
        assert_eq!(read(&alerts, "QuestResRef").as_deref(), Some("cod_b"));
        assert_eq!(read(&alerts, "QuestName").as_deref(), Some(""));
        assert_eq!(read(&alerts, "QuestCompleted").as_deref(), Some("0"));
        assert_eq!(read(&alerts, "WasUber").as_deref(), Some("0"));
        alerts.codex_alert(GameMode::Explore, "cod_a", true);
        assert_eq!(read(&alerts, "WasUber").as_deref(), Some("1"));
        alerts.codex_alert(GameMode::Explore, "cod_a", false);
        assert_eq!(read(&alerts, "WasUber").as_deref(), Some("0"));
    }

    /// `AddCodexAlert` 0x00629D00 notifies `Alerts` (slot +0x24 at 0x00629D9F) on each call outside loading, even when
    /// the fields are the same, so the list's digest changes; `UberAlerts` is not notified. It touches only the type 2
    /// record: the other types' alerts are as they were.
    #[test]
    fn add_codex_alert_0x00629d00_notifies_alerts_on_every_call_and_leaves_other_types_alone() {
        let mut alerts = Alerts::default();
        alerts.journal_alert(GameMode::Explore, "q", "Quest", true, false);
        alerts.add_approval_change(7, "Alistair".into(), 2);
        let before = alerts.list.clone();
        let notified = alerts.notified;
        alerts.codex_alert(GameMode::Explore, "cod_a", true);
        assert_eq!(alerts.list[..2], before[..]);
        assert_eq!(alerts.notified, notified + 1);
        let digest = get(&[], &alerts, &["Alerts"]);
        alerts.codex_alert(GameMode::Explore, "cod_a", true);
        assert_eq!(alerts.notified, notified + 2);
        assert_ne!(get(&[], &alerts, &["Alerts"]), digest);
        assert_eq!(alerts.uber_notified, 0);
    }

    /// A codex entry's alert is one record of type 2, rewritten in place (AddCodexAlert 0x00629D00) and never raised
    /// while loading; its banner, played, leaves that small alert silent (HideUberAlert 0x00629E50 passes 1).
    #[test]
    fn a_codex_banner_ends_in_the_one_codex_alert() {
        let mut alerts = Alerts::default();
        alerts.codex_alert(GameMode::Loading, "cod_a", false);
        assert!(alerts.list.is_empty());
        alerts.codex_alert(GameMode::Explore, "cod_a", false);
        alerts.uber_codex_alert("cod_b", "Bees");
        alerts.hide_uber_alert(GameMode::Explore, |_| false);
        assert!(alerts.uber.is_empty());
        assert_eq!(alerts.list.len(), 1);
        let a = &alerts.list[0];
        assert_eq!((a.kind, a.quest_resref.as_str()), (ALERT_CODEX, "cod_b"));
        assert!(a.was_uber);
    }

    /// `Notifications::FindByType` 0x00628500, through `RemoveByType` 0x00628970: of several alerts of the type, the
    /// first in the list (the JZ at 0x0062854E) is the one found; the later stays, and the journal alert
    /// (`GetOrCreateByType` 0x00629B90) rewrites the first one too, not adding another. No alert of the type, the list
    /// empty or not, is -1 (0x0062855F): nothing removed, no notice; the add that asks (`AddItemsReceived` 0x00629620)
    /// makes one. It searches `Alerts` (+0x68, 0x00628503) only: a queued codex banner of the type is not found, so
    /// `RemoveByType` leaves it and `GetOrCreateByType` (through `AddCodexAlert`) makes a small alert.
    #[test]
    fn find_by_type_0x00628500_finds_the_first_of_the_type_in_alerts_alone() {
        let mut alerts = Alerts::default();
        alerts.list.push(AlertView::of(ALERT_MONEY));
        alerts.list.push(AlertView {
            quest_resref: "first".into(),
            ..AlertView::of(ALERT_QUEST)
        });
        alerts.list.push(AlertView {
            quest_resref: "second".into(),
            ..AlertView::of(ALERT_QUEST)
        });
        alerts.hide(ALERT_QUEST);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(alerts.list[0].kind, ALERT_MONEY);
        assert_eq!(alerts.list[1].quest_resref, "second");
        alerts.journal_alert(GameMode::Explore, "q", "Quest", false, false);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(alerts.list[1].quest_resref, "q");

        let mut alerts = Alerts::default();
        alerts.hide(ALERT_QUEST);
        assert!(alerts.list.is_empty());
        assert_eq!(alerts.notified, 0);
        alerts.list.push(AlertView::of(ALERT_MONEY));
        alerts.hide(ALERT_QUEST);
        assert_eq!(alerts.list.len(), 1);
        assert_eq!(alerts.notified, 0);
        alerts.add_items_received();
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(alerts.list[1].kind, ALERT_ITEMS_RECEIVED);

        let mut alerts = Alerts::default();
        alerts.uber_codex_alert("cod_a", "Ants");
        alerts.hide(ALERT_CODEX);
        assert_eq!(alerts.uber.len(), 1);
        assert_eq!(alerts.notified, 0);
        alerts.codex_alert(GameMode::Explore, "cod_b", false);
        assert_eq!(alerts.list.len(), 1);
        assert_eq!(alerts.list[0].kind, ALERT_CODEX);
        assert!(alerts.list[0].new);
        assert_eq!(alerts.uber.len(), 1);
    }

    /// `Notifications::RemoveByType` 0x00628970: with no alert of the type (FindByType -1, the JZ at 0x00628983)
    /// nothing is removed and nothing notified. Only the first of the type goes (RemoveAt at 0x006289C6); the later one
    /// of the type and the others stay, in order. A removal notifies `Alerts` once (slot +0x24, 0x006289D2);
    /// `UberAlerts` is neither touched nor notified. `Notifications::SetLevelUp` 0x00629770 calls `RemoveByType(4)`
    /// once its last creature is cleared: the level-up alert goes, the list notified once, the other alerts left.
    #[test]
    fn remove_by_type_0x00628970_takes_the_first_of_the_type_and_notifies_once() {
        let mut alerts = Alerts::default();
        alerts.list.push(AlertView::of(ALERT_MONEY));
        alerts.list.push(AlertView::of(ALERT_CODEX));
        let before = alerts.list.clone();
        alerts.hide(ALERT_QUEST);
        assert_eq!(alerts.list, before);
        assert_eq!((alerts.notified, alerts.uber_notified), (0, 0));

        let mut alerts = Alerts::default();
        alerts.list.push(AlertView::of(ALERT_MONEY));
        alerts.list.push(AlertView {
            quest_resref: "a".into(),
            ..AlertView::of(ALERT_QUEST)
        });
        alerts.list.push(AlertView::of(ALERT_CODEX));
        alerts.list.push(AlertView {
            quest_resref: "b".into(),
            ..AlertView::of(ALERT_QUEST)
        });
        alerts.uber_codex_alert("cod_a", "Ants");
        let uber_before = alerts.uber_notified;
        alerts.hide(ALERT_QUEST);
        let kinds: Vec<i32> = alerts.list.iter().map(|a| a.kind).collect();
        assert_eq!(kinds, [ALERT_MONEY, ALERT_CODEX, ALERT_QUEST]);
        assert_eq!(alerts.list[2].quest_resref, "b");
        assert_eq!(alerts.notified, 1);
        assert_eq!(alerts.uber_notified, uber_before);
        assert_eq!(alerts.uber.len(), 1);

        let mut alerts = Alerts::default();
        alerts.list.push(AlertView::of(ALERT_MONEY));
        alerts.set_level_up(7, true);
        let notified = alerts.notified;
        alerts.set_level_up(7, false);
        assert_eq!(alerts.list.len(), 1);
        assert_eq!(alerts.list[0].kind, ALERT_MONEY);
        assert_eq!(alerts.notified, notified + 1);
    }

    /// `Notifications::AddMoney` 0x00629690: in the loading mode (the JZ at 0x006296A2) nothing, the money alert
    /// already up left as it is and nothing notified. With no type 5 alert a fresh one is appended last (0x006296E9),
    /// otherwise as `Alert::Alert` makes it.
    #[test]
    fn add_money_0x00629690_does_nothing_while_loading_else_appends_a_fresh_alert_last() {
        let mut alerts = Alerts::default();
        alerts.add_money(GameMode::Loading, 5);
        assert!(alerts.list.is_empty());
        assert_eq!(alerts.notified, 0);
        alerts.add_items_received();
        alerts.add_money(GameMode::Explore, 5);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(
            alerts.list[1],
            AlertView {
                amount: 5,
                ..AlertView::of(ALERT_MONEY)
            }
        );
        assert!(set(&mut alerts, "Party.Alerts.1.New", "0"));
        let (before, notified) = (alerts.list.clone(), alerts.notified);
        alerts.add_money(GameMode::Loading, 9);
        assert_eq!(alerts.list, before);
        assert_eq!(alerts.notified, notified);
    }

    /// `Notifications::AddMoney` 0x00629690 (FindByType 0x00628500): the first money alert is rewritten, with `New` set
    /// again (0x00629737) though the movie wrote it 0, and `IntegerArg` the amount passed (0x0062974F), replacing the
    /// last, a negative one as given; a second one and the other alerts stay as they were, no record added.
    #[test]
    fn add_money_0x00629690_rewrites_only_the_first_money_alert_as_new_with_the_amount() {
        let mut alerts = Alerts::default();
        alerts.list.push(AlertView::of(ALERT_ITEMS_RECEIVED));
        alerts.list.push(AlertView {
            amount: 1,
            new: false,
            ..AlertView::of(ALERT_MONEY)
        });
        alerts.list.push(AlertView {
            amount: 2,
            new: false,
            ..AlertView::of(ALERT_MONEY)
        });
        let others = (alerts.list[0].clone(), alerts.list[2].clone());
        alerts.add_money(GameMode::Explore, 8);
        assert_eq!(alerts.list.len(), 3);
        assert_eq!((alerts.list[1].amount, alerts.list[1].new), (8, true));
        assert_eq!((alerts.list[0].clone(), alerts.list[2].clone()), others);
        alerts.add_money(GameMode::Explore, -12);
        assert_eq!(
            get(&[], &alerts, &["Alerts", "1", "IntegerArg"]).as_deref(),
            Some("-12")
        );
    }

    /// `Notifications::AddMoney` 0x00629690: `Alerts` notified twice for a new alert (0x006296F5 and 0x00629758), once
    /// for a rewrite; `UberAlerts` untouched.
    #[test]
    fn add_money_0x00629690_notifies_twice_when_made_once_when_rewritten() {
        let mut alerts = Alerts::default();
        alerts.add_money(GameMode::Explore, 5);
        assert_eq!(alerts.notified, 2);
        alerts.add_money(GameMode::Explore, 6);
        assert_eq!(alerts.notified, 3);
        assert!(alerts.uber.is_empty());
        assert_eq!(alerts.uber_notified, 0);
    }

    /// A money alert shows the last amount, not a running total (`AddMoney` 0x00629690): from no alert, two adds make
    /// one money alert, new, with the second amount.
    #[test]
    fn money_alert_replaces_amount_and_loading_raises_none() {
        let mut alerts = Alerts::default();
        alerts.add_money(GameMode::Loading, 5);
        assert!(alerts.list.is_empty());
        alerts.add_money(GameMode::Explore, 5);
        alerts.add_money(GameMode::Explore, 7);
        let money: Vec<_> = alerts.list.iter().filter(|a| a.kind == ALERT_MONEY).collect();
        assert_eq!((money.len(), money[0].amount, money[0].new), (1, 7, true));
    }

    /// The banners queue in order (AddUberQuestAlert 0x00628FE0, no dedup, no mode test); HideUberAlert (0x00629E50)
    /// pops the head and leaves the small alert, silent (WasUber 1), completed as the journal has it.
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
        alerts.hide_uber_alert(GameMode::Explore, |_| false);
        assert_ne!(get(&[], &alerts, &["UberAlerts"]), digest);
        assert_eq!(alerts.uber.len(), 2);
        assert!(alerts.uber[0].new);
        let small = &alerts.list[0];
        assert_eq!((small.kind, small.quest_resref.as_str()), (ALERT_QUEST, "q1"));
        assert!(small.was_uber && !small.quest_completed && small.new);
        alerts.hide_uber_alert(GameMode::Explore, |_| false);
        // A plot completed meanwhile says "completed"; the small alert is the same record.
        alerts.hide_uber_alert(GameMode::Explore, |r| r == "q2");
        assert!(alerts.uber.is_empty());
        assert_eq!(alerts.list.len(), 1);
        assert_eq!(alerts.list[0].quest_resref, "q2");
        assert!(alerts.list[0].quest_completed);
        // An empty queue: nothing.
        let digest = get(&[], &alerts, &["UberAlerts"]);
        alerts.hide_uber_alert(GameMode::Explore, |_| false);
        assert_eq!(get(&[], &alerts, &["UberAlerts"]), digest);
        // In the loading mode the banner still goes, with no small alert.
        alerts.hide(ALERT_QUEST);
        alerts.uber_quest_alert("q4", "Fourth", 0);
        alerts.hide_uber_alert(GameMode::Loading, |_| false);
        assert!(alerts.uber.is_empty() && alerts.list.is_empty());
    }

    /// An ability banner ends in the one small ability alert, as a quest's does (`HideUberAlert` 0x00629E50 case 7
    /// calls `AddAbilityAlert(creature, ability, 1)`).
    #[test]
    fn an_ability_banner_ends_in_the_small_ability_alert() {
        let mut alerts = Alerts::default();
        alerts.add_uber_ability_alert(CREATURE, ABILITY, ABILITY_TYPE, Some("p"), "Name", "icon");
        alerts.hide_uber_alert(GameMode::Explore, |_| false);
        assert!(alerts.uber.is_empty());
        let a = alerts.list.iter().find(|a| a.kind == ALERT_ABILITY).unwrap();
        // The small alert is given the record's +0x68, the ability's AbilityType (0x00629E01), not its id.
        assert_eq!((a.object, a.amount, a.was_uber), (CREATURE, ABILITY_TYPE, true));
    }

    /// `HideUberAlert` 0x00629E69/0x00629E77: an empty `UberAlerts`, nothing made and neither list notified.
    /// 0x00629F72, 0x00629F86: the head alone goes, the rest in order, `UberAlerts` notified once. 0x00629ECF: a banner
    /// of another type (an area, a specialization unlocked) only goes, leaving no small alert.
    #[test]
    fn hide_uber_alert_0x00629e50_takes_the_head_banner_alone_and_notifies_once() {
        let mut alerts = Alerts::default();
        alerts.hide_uber_alert(GameMode::Explore, |_| true);
        assert!(alerts.list.is_empty() && alerts.uber.is_empty());
        assert_eq!((alerts.notified, alerts.uber_notified), (0, 0));

        alerts.uber_quest_alert("q1", "First", 0);
        alerts.uber_codex_alert("c1", "Codex");
        alerts.uber_quest_alert("q2", "Second", 0);
        let before = alerts.uber_notified;
        alerts.hide_uber_alert(GameMode::Explore, |_| false);
        assert_eq!(alerts.uber_notified, before + 1);
        let left: Vec<_> = alerts.uber.iter().map(|a| a.quest_resref.as_str()).collect();
        assert_eq!(left, ["c1", "q2"]);

        let mut alerts = Alerts::default();
        alerts.uber_notification(ALERT_AREA_UNLOCKED, "a", "b");
        alerts.uber_notification(ALERT_SPEC_UNLOCKED, "c", "d");
        let before = alerts.uber_notified;
        alerts.hide_uber_alert(GameMode::Explore, |_| true);
        alerts.hide_uber_alert(GameMode::Explore, |_| true);
        assert!(alerts.uber.is_empty());
        assert_eq!(alerts.uber_notified, before + 2);
        assert!(alerts.list.is_empty());
        assert_eq!(alerts.notified, 0);
    }

    /// `HideUberAlert` 0x00629F0C to 0x00629F5A: a quest banner leaves `AddJournalAlert(QuestResRef, QuestName,
    /// completed, 1)`, completed as the journal has it when the banner is hidden.
    #[test]
    fn a_quest_banner_leaves_the_journal_alert_completed_as_the_journal_says() {
        let mut alerts = Alerts::default();
        alerts.uber_quest_alert("q1", "First", 3);
        alerts.hide_uber_alert(GameMode::Explore, |r| r == "q1");
        assert_eq!(alerts.list.len(), 1);
        let a = &alerts.list[0];
        assert_eq!(
            (a.kind, a.quest_resref.as_str(), a.quest_name.as_str()),
            (ALERT_QUEST, "q1", "First")
        );
        assert!(a.quest_completed && a.was_uber && a.new);
        assert_eq!(alerts.notified, 1);
        alerts.uber_quest_alert("q2", "Second", 0);
        alerts.hide_uber_alert(GameMode::Explore, |r| r == "q1");
        assert_eq!(alerts.list.len(), 1);
        assert_eq!(alerts.list[0].quest_resref, "q2");
        assert!(!alerts.list[0].quest_completed);
    }

    /// `ForScript_ShowSpecUnlockedNotification` 0x00628E10: the new alert goes at the end of UberAlerts (push_back at
    /// 0x00628F81) with CustomText and CustomIcon set (0x00628F51, 0x00628F67), and the list is notified once (+0x24 at
    /// 0x00628F8D).
    #[test]
    fn spec_unlocked_notification_0x00628e10_goes_last_and_notifies() {
        let mut alerts = Alerts::default();
        alerts.uber_notification(ALERT_AREA_UNLOCKED, "a", "b");
        let before = alerts.uber_notified;
        alerts.uber_notification(ALERT_SPEC_UNLOCKED, "Templar", "ico_spec");
        assert_eq!(alerts.uber.len(), 2);
        let last = alerts.uber.back().unwrap();
        assert_eq!(
            (last.kind, last.custom_text.as_str(), last.custom_icon.as_str()),
            (ALERT_SPEC_UNLOCKED, "Templar", "ico_spec")
        );
        assert_eq!(alerts.uber_notified, before + 1);
    }

    /// `HideUberAlert` has no mode test: while loading the banner still goes, notified; the small quest and codex
    /// alerts are dropped by `AddJournalAlert` (0x00629CAE) and `AddCodexAlert`'s own tests; an ability's (no mode
    /// test) is made.
    #[test]
    fn hiding_while_loading_drops_only_the_quest_and_codex_alerts() {
        let mut alerts = Alerts::default();
        alerts.uber_quest_alert("q1", "First", 0);
        alerts.uber_codex_alert("c1", "Codex");
        alerts.add_uber_ability_alert(CREATURE, ABILITY, ABILITY_TYPE, None, "A", "i");
        let before = alerts.uber_notified;
        alerts.hide_uber_alert(GameMode::Loading, |_| false);
        alerts.hide_uber_alert(GameMode::Loading, |_| false);
        assert!(alerts.list.is_empty());
        assert_eq!(alerts.notified, 0);
        alerts.hide_uber_alert(GameMode::Loading, |_| false);
        assert!(alerts.uber.is_empty());
        assert_eq!(alerts.uber_notified, before + 3);
        let kinds: Vec<_> = alerts.list.iter().map(|a| a.kind).collect();
        assert_eq!(kinds, [ALERT_ABILITY]);
    }

    /// One alert of a type at a time: a second tactics slot, offer or connection-lost notice makes none (0x00629870,
    /// 0x00629AB0, 0x00629B20), while an ability alert is rewritten in place (0x00629DC0) and an uber one appended
    /// (0x006291C0).
    #[test]
    fn one_alert_per_type_except_uber_abilities() {
        let mut alerts = Alerts::default();
        alerts.add_tactics_slot_alert(3, 2);
        alerts.add_tactics_slot_alert(4, 3);
        alerts.add_plain_alert(GameMode::Explore, ALERT_OFFER);
        alerts.add_plain_alert(GameMode::Explore, ALERT_OFFER);
        alerts.add_ability_alert(3, Some(10), false);
        alerts.add_ability_alert(4, Some(11), true);
        alerts.add_ability_alert(4, None, true);
        assert_eq!(alerts.list.len(), 3);
        let tactics = alerts.list.iter().find(|a| a.kind == ALERT_TACTICS_SLOT).unwrap();
        assert_eq!((tactics.object, tactics.amount), (3, 2));
        let ability = alerts.list.iter().find(|a| a.kind == ALERT_ABILITY).unwrap();
        assert_eq!((ability.object, ability.amount, ability.was_uber), (4, 11, true));
        alerts.add_uber_ability_alert(CREATURE, ABILITY, ABILITY_TYPE, None, "A", "i");
        alerts.add_uber_ability_alert(CREATURE, ABILITY_TYPE, ABILITY_TYPE, None, "B", "j");
        assert_eq!(alerts.uber.len(), 2);
    }

    /// `ForScript_ShowAreaUnlockedNotification` 0x00629360: each call appends one alert at the back of UberAlerts
    /// (push_back at 0x00629402), behind those there, nothing replaced even for the same area; its Type is 10 (`PUSH
    /// 0xa`, 0x006293B2), CustomText (+0x100, 0x006293C8) the name and CustomIcon (+0x128, 0x006293DE) the image as
    /// given, an empty one too; the rest of the record is as `Alert::Alert` (0x00627DD0) leaves it; UberAlerts is
    /// notified once a call (0x0062940E), a repeat of the same fields too, so its digest changes each time.
    #[test]
    fn area_unlocked_notification_0x00629360_appends_a_fresh_alert_each_call() {
        let mut alerts = Alerts::default();
        alerts.uber_notification(ALERT_SPEC_UNLOCKED, "Templar", "ico_spec");
        alerts.uber_notification(ALERT_AREA_UNLOCKED, "Orzammar", "img");
        let digest = get(&[], &alerts, &["UberAlerts"]);
        alerts.uber_notification(ALERT_AREA_UNLOCKED, "Orzammar", "img");
        alerts.uber_notification(ALERT_AREA_UNLOCKED, "", "img");
        alerts.uber_notification(ALERT_AREA_UNLOCKED, "Orzammar", "");
        let got: Vec<(i32, &str)> = alerts.uber.iter().map(|a| (a.kind, a.custom_text.as_str())).collect();
        assert_eq!(
            got,
            [
                (ALERT_SPEC_UNLOCKED, "Templar"),
                (ALERT_AREA_UNLOCKED, "Orzammar"),
                (ALERT_AREA_UNLOCKED, "Orzammar"),
                (ALERT_AREA_UNLOCKED, ""),
                (ALERT_AREA_UNLOCKED, "Orzammar")
            ]
        );
        assert!(alerts.list.is_empty());
        assert_eq!((alerts.uber_notified, alerts.notified), (5, 0));
        assert_ne!(get(&[], &alerts, &["UberAlerts"]), digest);
        let read = |n: &str, f: &str| get(&[], &alerts, &["UberAlerts", n, f]);
        assert_eq!(read("1", "Type").as_deref(), Some("10"));
        assert_eq!(read("1", "CustomIcon").as_deref(), Some("img"));
        assert_eq!(read("3", "CustomIcon").as_deref(), Some("img"));
        assert_eq!(read("4", "CustomIcon").as_deref(), Some(""));
        assert_fresh_but(&alerts, "UberAlerts", "1", &["CustomText", "CustomIcon"]);
    }

    /// `Notifications::AddUberAbilityAlert` 0x006291C0 (push_back at 0x00629316): a type 7 record appended behind the
    /// banners queued, one per call, the same creature and ability twice making two. `ObjectID` (+0x68) is the creature
    /// (0x0062926B), `IntegerArg` (+0x160) the ability (0x0062927D); `Portrait` (+0x78) is the creature's (+0x4C0) when
    /// it exists (the JZ at 0x0062928E), else left empty as the new record has it; `CustomText` (+0x100) is the name's
    /// text (0x006292E6) and `CustomIcon` (+0x128) the icon (0x006292FB); the rest is as `Alert::Alert` (0x00627DD0)
    /// makes it. `UberAlerts` is notified once a call (0x00629322); `Alerts` neither changed nor notified; no mode to
    /// test, so nothing else gates it.
    #[test]
    fn add_uber_ability_alert_0x006291c0_appends_one_fresh_banner_a_call() {
        let mut alerts = Alerts::default();
        alerts.uber_codex_alert("cod_a", "Ants");
        let uber = alerts.uber_notified;
        alerts.add_uber_ability_alert(CREATURE, ABILITY, ABILITY_TYPE, Some("po_hero"), "Cleave", "ico_cleave");
        alerts.add_uber_ability_alert(CREATURE, ABILITY, ABILITY_TYPE, None, "Cleave", "ico_cleave");
        let kinds: Vec<i32> = alerts.uber.iter().map(|a| a.kind).collect();
        assert_eq!(kinds, [ALERT_CODEX, ALERT_ABILITY, ALERT_ABILITY]);
        let a = &alerts.uber[1];
        assert_eq!((a.object, a.amount), (CREATURE, ABILITY));
        assert_eq!(
            get(&[], &alerts, &["UberAlerts", "1", "ObjectID"]).as_deref(),
            Some("3")
        );
        assert_eq!(
            get(&[], &alerts, &["UberAlerts", "1", "IntegerArg"]).as_deref(),
            Some("101")
        );
        assert_eq!(
            (alerts.uber[1].portrait.as_str(), alerts.uber[2].portrait.as_str()),
            ("po_hero", "")
        );
        assert_eq!(
            (a.custom_text.as_str(), a.custom_icon.as_str()),
            ("Cleave", "ico_cleave")
        );
        assert_fresh_but(
            &alerts,
            "UberAlerts",
            "1",
            &["ObjectID", "IntegerArg", "Portrait", "CustomText", "CustomIcon"],
        );
        assert_eq!(alerts.uber_notified, uber + 2);
        assert!(alerts.list.is_empty());
        assert_eq!(alerts.notified, 0);
    }

    /// `AddUberQuestAlert` 0x00628FE0: each banner is appended behind those already queued (0x006290B1), a fresh record
    /// each call (0x0062900A/0x00629024), the list never searched, the same quest twice queuing two; Type 1
    /// (0x00629038); QuestResRef and QuestName as given (0x0062905C, 0x00629072); IntegerArg the priority (0x0062909B);
    /// QuestCompleted 0 (0x00629083), the rest as `Alert::Alert` leaves it. UberAlerts is notified on every call
    /// (0x006290BD), even for the same quest; Alerts left alone.
    #[test]
    fn uber_quest_alert_0x00628fe0_queues_a_fresh_record_each_call() {
        let mut alerts = Alerts::default();
        let small = get(&[], &alerts, &["Alerts"]);
        let first = get(&[], &alerts, &["UberAlerts"]);
        alerts.uber_quest_alert("q1", "First", 1);
        let second = get(&[], &alerts, &["UberAlerts"]);
        assert_ne!(second, first);
        alerts.uber_quest_alert("q1", "First", 1);
        assert_ne!(get(&[], &alerts, &["UberAlerts"]), second);
        alerts.uber_quest_alert("den200pt_main", "Lost in the Market", 0);
        assert_eq!(alerts.uber[0], alerts.uber[1]);
        let order: Vec<_> = alerts.uber.iter().map(|a| a.quest_resref.as_str()).collect();
        assert_eq!(order, ["q1", "q1", "den200pt_main"]);
        let read = |n: &str, f: &str| get(&[], &alerts, &["UberAlerts", n, f]);
        assert_eq!(alerts.uber[0].kind, ALERT_QUEST);
        assert_eq!(read("0", "Type").as_deref(), Some("1"));
        assert_eq!(read("2", "QuestResRef").as_deref(), Some("den200pt_main"));
        assert_eq!(read("2", "QuestName").as_deref(), Some("Lost in the Market"));
        assert_eq!(read("0", "IntegerArg").as_deref(), Some("1"));
        assert_eq!(read("2", "IntegerArg").as_deref(), Some("0"));
        assert_fresh_but(&alerts, "UberAlerts", "0", &["QuestResRef", "QuestName", "IntegerArg"]);
        assert_eq!(alerts.uber_notified, 3);
        assert_eq!(get(&[], &alerts, &["Alerts"]), small);
        assert!(alerts.list.is_empty());
    }

    /// `AddUberCodexAlert` 0x006290E0: a fresh record each call (0x0062910A/0x0062919B), appended behind the queue,
    /// never merged; Type 2 (0x00629138); QuestResRef the entry's resref and QuestName its name (0x0062915C,
    /// 0x00629172); QuestCompleted 0 (0x00629183), IntegerArg unwritten (0) and the rest as `Alert::Alert` leaves it.
    /// UberAlerts is notified on every call (0x006291A7), even for the same entry; Alerts left alone.
    #[test]
    fn uber_codex_alert_0x006290e0_queues_a_fresh_record_each_call() {
        let mut alerts = Alerts::default();
        let small = get(&[], &alerts, &["Alerts"]);
        let first = get(&[], &alerts, &["UberAlerts"]);
        alerts.uber_codex_alert("cod_a", "Ants");
        let second = get(&[], &alerts, &["UberAlerts"]);
        assert_ne!(second, first);
        alerts.uber_codex_alert("cod_b", "Bees");
        alerts.uber_codex_alert("cod_a", "Ants");
        alerts.uber_codex_alert("cod_cha_wynne", "Wynne");
        let order: Vec<_> = alerts.uber.iter().map(|a| a.quest_resref.as_str()).collect();
        assert_eq!(order, ["cod_a", "cod_b", "cod_a", "cod_cha_wynne"]);
        let read = |n: &str, f: &str| get(&[], &alerts, &["UberAlerts", n, f]);
        assert_eq!(alerts.uber[0].kind, ALERT_CODEX);
        assert_eq!(read("0", "Type").as_deref(), Some("2"));
        assert_eq!(read("3", "QuestName").as_deref(), Some("Wynne"));
        assert_fresh_but(&alerts, "UberAlerts", "0", &["QuestResRef", "QuestName"]);
        assert_eq!(alerts.uber_notified, 4);
        assert_eq!(get(&[], &alerts, &["Alerts"]), small);
        assert!(alerts.list.is_empty());
    }

    /// `AddApprovalChange` 0x006298F3: an amount of 0 makes, changes and notifies nothing. 0x00629993 to 0x006299F1:
    /// none for the follower, a new type 8 alert appended, New, ObjectID the follower and IntegerArg the amount, the
    /// list notified. 0x00629959/0x00629985: only a type 8 alert of that ObjectID is the follower's; another type about
    /// the same creature, and another follower's, are passed over.
    #[test]
    fn add_approval_change_0x006298f0_appends_an_alert_for_a_follower_with_none() {
        let mut alerts = Alerts::default();
        alerts.add_approval_change(7, "A".into(), 0);
        assert!(alerts.list.is_empty());
        assert_eq!(alerts.notified, 0);
        alerts.add_approval_change(7, "A".into(), 4);
        let before = alerts.list.clone();
        alerts.add_approval_change(7, "A".into(), 0);
        assert_eq!(alerts.list, before);
        assert_eq!(alerts.notified, 1);

        let mut alerts = Alerts::default();
        alerts.add_money(GameMode::Explore, 10);
        let notified = alerts.notified;
        alerts.add_approval_change(7, "A".into(), -4);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(alerts.notified, notified + 1);
        let read = |f: &'static str| get(&[], &alerts, &["Alerts", "1", f]);
        assert_eq!(read("Type").as_deref(), Some("8"));
        assert_eq!(read("ObjectID").as_deref(), Some("7"));
        assert_eq!(read("IntegerArg").as_deref(), Some("-4"));
        assert_eq!(read("New").as_deref(), Some("1"));
        assert_eq!(read("WasUber").as_deref(), Some("0"));

        let mut alerts = Alerts::default();
        alerts.add_tactics_slot_alert(7, 2);
        alerts.add_approval_change(9, "B".into(), 1);
        alerts.add_approval_change(7, "A".into(), 3);
        let got: Vec<_> = alerts.list.iter().map(|a| (a.kind, a.object, a.amount)).collect();
        assert_eq!(
            got,
            [
                (ALERT_TACTICS_SLOT, 7, 2),
                (ALERT_APPROVAL, 9, 1),
                (ALERT_APPROVAL, 7, 3)
            ]
        );
    }

    /// `AddApprovalChange` 0x00629A4B/0x00629A93: a still New alert takes the sum, stays New in its place, notified;
    /// the sum is a 32-bit ADD, wrapping. 0x00629A69/0x00629A77: a sum of 0 removes the alert, the rest in order, the
    /// list notified. 0x00629A5E/0x00629A93: a played alert (New 0) is made New with this amount alone, never removed.
    /// It notifies `Alerts` (+0x68) alone; `UberAlerts` is untouched.
    #[test]
    fn add_approval_change_0x006298f0_sums_a_new_alert_and_restarts_a_played_one() {
        let mut alerts = Alerts::default();
        alerts.add_approval_change(7, "A".into(), 5);
        alerts.add_approval_change(9, "B".into(), 1);
        alerts.add_approval_change(7, "A".into(), 3);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(alerts.notified, 3);
        let a = &alerts.list[0];
        assert_eq!((a.object, a.amount, a.new), (7, 8, true));

        let mut alerts = Alerts::default();
        alerts.uber_codex_alert("cod_a", "Ants");
        let uber = get(&[], &alerts, &["UberAlerts"]);
        alerts.add_approval_change(5, "C".into(), 2);
        alerts.add_approval_change(7, "A".into(), 5);
        alerts.add_approval_change(9, "B".into(), 1);
        alerts.add_approval_change(7, "A".into(), -5);
        assert_eq!(alerts.notified, 4);
        let left: Vec<_> = alerts.list.iter().map(|a| a.object).collect();
        assert_eq!(left, [5, 9]);
        assert_eq!(get(&[], &alerts, &["UberAlerts"]), uber);
        assert_eq!(alerts.uber.len(), 1);

        let mut alerts = Alerts::default();
        alerts.add_approval_change(7, "A".into(), 5);
        assert!(set(&mut alerts, "Party.Alerts.0.New", "0"));
        alerts.add_approval_change(7, "A".into(), -5);
        assert_eq!(alerts.list.len(), 1);
        assert_eq!(alerts.notified, 2);
        let a = &alerts.list[0];
        assert_eq!((a.amount, a.new), (-5, true));

        let mut alerts = Alerts::default();
        alerts.add_approval_change(7, "A".into(), i32::MAX);
        alerts.add_approval_change(7, "A".into(), 2);
        assert_eq!(alerts.list[0].amount, i32::MIN + 1);
    }

    /// The two plain alerts, one rule over two types (`add_plain_alert`): type 9, `AddOfferAlert` (0x00629AB0), and
    /// type 12, `AddConnectionLostAlert` (0x00629B20). In the loading mode nothing is made and nothing notified
    /// (0x00629ABF, 0x00629B32). With none there, a new alert of the type is appended as `Alert::Alert` leaves it,
    /// behind the alerts of other types (`FindByType` 0x0062854C compares the type alone; 0x00629AD2 to 0x00629B0E,
    /// 0x00629B48 to 0x00629B6E), `Alerts` notified once (0x00629B7E); `UberAlerts` untouched. With one there, played
    /// or not, nothing is made, changed or notified (0x00629AD0, 0x00629B40).
    #[test]
    fn add_offer_alert_0x00629ab0_and_connection_lost_alert_0x00629b20_append_one_new_alert() {
        for (kind, other) in [
            (ALERT_OFFER, ALERT_CONNECTION_LOST),
            (ALERT_CONNECTION_LOST, ALERT_OFFER),
        ] {
            let mut alerts = Alerts::default();
            alerts.add_plain_alert(GameMode::Loading, kind);
            assert!(alerts.list.is_empty(), "{kind}");
            assert_eq!(alerts.notified, 0);
            alerts.add_approval_change(7, "A".into(), 2);
            alerts.add_plain_alert(GameMode::Explore, other);
            alerts.add_plain_alert(GameMode::Explore, kind);
            let kinds: Vec<_> = alerts.list.iter().map(|a| a.kind).collect();
            assert_eq!(kinds, [ALERT_APPROVAL, other, kind]);
            assert_eq!(alerts.notified, 3, "{kind}");
            assert_eq!(get(&[], &alerts, &["Alerts", "2", "Type"]), Some(kind.to_string()));
            assert_fresh_but(&alerts, "Alerts", "2", &[]);
            assert!(set(&mut alerts, "Party.Alerts.2.New", "0"));
            alerts.add_plain_alert(GameMode::Explore, kind);
            assert_eq!((alerts.list.len(), alerts.notified), (3, 3), "{kind}");
            assert!(!alerts.list[2].new);
            assert!(alerts.uber.is_empty());
            assert_eq!(alerts.uber_notified, 0);
        }
    }

    /// `AddScreenshotAlert` 0x00629C20: in the loading mode (0x00629C31) nothing made or changed and nothing notified.
    /// With no type 0 alert (`GetOrCreateByType(0)` 0x00629B90 missing) a new one, as `Alert::Alert` leaves it, is
    /// appended behind the alerts of other types; one there is rewritten in place (0x00629BE2), its `New` as the movie
    /// left it, the arguments in order to CustomText, CustomIcon and WasUber (0x00629C49, 0x00629C5F, 0x00629C75), a
    /// rewrite replacing all three. `Alerts` (+0x68) is notified once a call, a rewrite too (0x00629C8E); `UberAlerts`
    /// untouched.
    #[test]
    fn add_screenshot_alert_0x00629c20_makes_or_rewrites_the_one_alert() {
        let mut alerts = Alerts::default();
        alerts.add_screenshot_alert(GameMode::Loading, "a", "b", true);
        assert!(alerts.list.is_empty());
        assert_eq!(alerts.notified, 0);
        alerts.add_approval_change(7, "A".into(), 2);
        alerts.add_plain_alert(GameMode::Explore, ALERT_OFFER);
        alerts.add_screenshot_alert(GameMode::Explore, "a", "b", true);
        let kinds: Vec<_> = alerts.list.iter().map(|a| a.kind).collect();
        assert_eq!(kinds, [ALERT_APPROVAL, ALERT_OFFER, ALERT_SCREENSHOT]);
        let read = |alerts: &Alerts, f: &str| get(&[], alerts, &["Alerts", "2", f]);
        assert_eq!(read(&alerts, "Type").as_deref(), Some("0"));
        assert_eq!(read(&alerts, "CustomText").as_deref(), Some("a"));
        assert_eq!(read(&alerts, "CustomIcon").as_deref(), Some("b"));
        assert_eq!(read(&alerts, "WasUber").as_deref(), Some("1"));
        assert_fresh_but(&alerts, "Alerts", "2", &["CustomText", "CustomIcon", "WasUber"]);
        assert_eq!(alerts.notified, 3);
        alerts.add_screenshot_alert(GameMode::Loading, "c", "d", false);
        assert_eq!(
            (read(&alerts, "CustomText").as_deref(), alerts.notified),
            (Some("a"), 3)
        );
        assert_eq!(
            read(&alerts, "CustomIcon").as_deref(),
            Some("b"),
            "the loading call changes no icon"
        );
        assert_eq!(
            read(&alerts, "WasUber").as_deref(),
            Some("1"),
            "the loading call changes no WasUber"
        );

        assert!(set(&mut alerts, "Party.Alerts.2.New", "0"));
        let digest = get(&[], &alerts, &["Alerts"]);
        alerts.add_screenshot_alert(GameMode::Explore, "c", "d", false);
        assert_eq!(alerts.list.len(), 3);
        assert!(!alerts.list[2].new);
        assert_eq!(read(&alerts, "CustomText").as_deref(), Some("c"));
        assert_eq!(read(&alerts, "CustomIcon").as_deref(), Some("d"));
        assert_eq!(read(&alerts, "WasUber").as_deref(), Some("0"));
        assert_eq!(alerts.notified, 4);
        assert_ne!(get(&[], &alerts, &["Alerts"]), digest);
        assert!(alerts.uber.is_empty());
        assert_eq!(alerts.uber_notified, 0);
    }

    /// `Alert::Alert` 0x00627DD0 makes a record New (0x00627F3B, not yet shown), about no creature (ObjectID
    /// 0xFFFFFFFF, 0x00627E40), with IntegerArg 0, QuestCompleted and WasUber false (0x00627F50, 0x00627ED2,
    /// 0x00627F64) and Portrait, QuestResRef, QuestName, CustomText and CustomIcon empty (0x00627E64 to 0x00627F1D).
    /// The constructor's Type is 0 (0x00627E2F), the caller's kind written straight after: a record is of the kind it
    /// is made with, 0 the screenshot's.
    #[test]
    fn alert_0x00627dd0_makes_a_new_record_about_no_creature_of_the_kind_given() {
        let alerts = new_record(ALERT_OFFER);
        assert_eq!(alerts.list[0].object, 0xFFFF_FFFF);
        assert_fresh_but(&alerts, "Alerts", "0", &[]);
        assert_eq!(AlertView::of(ALERT_SCREENSHOT).kind, 0);
        let alerts = new_record(ALERT_SPEC_UNLOCKED);
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "Type"]).as_deref(), Some("11"));
        let alerts = new_record(ALERT_AREA_UNLOCKED);
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "Type"]).as_deref(), Some("10"));
    }

    /// `Alert::Alert` 0x00627FB0 to 0x006283A4 names its eleven members; any other name reads nothing, in either list.
    #[test]
    fn an_alerts_eleven_members_read_by_name() {
        let mut alerts = new_record(ALERT_QUEST);
        alerts.uber.push_back(AlertView::of(ALERT_QUEST));
        for list in ["Alerts", "UberAlerts"] {
            for f in [
                "Type",
                "ObjectID",
                "Portrait",
                "QuestResRef",
                "QuestName",
                "QuestCompleted",
                "CustomText",
                "CustomIcon",
                "New",
                "IntegerArg",
                "WasUber",
            ] {
                assert!(get(&[], &alerts, &[list, "0", f]).is_some(), "{list}.{f}");
            }
            assert_eq!(get(&[], &alerts, &[list, "0", "Amount"]), None);
            assert_eq!(get(&[], &alerts, &[list, "0", "type"]), None);
        }
    }

    /// `AddItemsReceived` (0x00629620) with no type 3 alert: one new alert pushed at the end of `Alerts` (0x0062966E),
    /// after the other alerts, which are left as they are, and the list notified (0x0062967E). The new alert has only
    /// its type set (slot 0x54 with 3, 0x0062965B): the rest as `Alert::Alert` leaves it.
    #[test]
    fn items_received_adds_one_fresh_alert_last_and_notifies_the_list() {
        let mut alerts = Alerts::default();
        alerts.add_money(GameMode::Explore, 9);
        alerts.add_tactics_slot_alert(5, 2);
        let before = alerts.list.clone();
        let digest = get(&[], &alerts, &["Alerts"]);
        alerts.add_items_received();
        assert_eq!(alerts.list.len(), 3);
        assert_eq!(alerts.list[..2], before[..]);
        assert_eq!(alerts.list[2].kind, ALERT_ITEMS_RECEIVED);
        assert_ne!(get(&[], &alerts, &["Alerts"]), digest, "the list notified");
        assert_eq!(get(&[], &alerts, &["Alerts", "2", "Type"]).as_deref(), Some("3"));
        assert_fresh_but(&alerts, "Alerts", "2", &[]);
    }

    /// With a type 3 alert anywhere in the list (`FindByType(3)` 0x00628500 not -1, the JNZ at 0x00629640): nothing,
    /// not a second alert, not the first made new again, no notice. Once it is hidden, the next makes a new one.
    #[test]
    fn a_second_items_received_while_one_is_up_does_nothing() {
        let mut alerts = Alerts::default();
        alerts.add_items_received();
        alerts.add_money(GameMode::Explore, 4);
        assert!(set(&mut alerts, "Party.Alerts.0.New", "0"));
        let digest = get(&[], &alerts, &["Alerts"]);
        alerts.add_items_received();
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(get(&[], &alerts, &["Alerts"]), digest, "no notice");
        assert_eq!(get(&[], &alerts, &["Alerts", "0", "New"]).as_deref(), Some("0"));
        alerts.hide(ALERT_ITEMS_RECEIVED);
        alerts.add_items_received();
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(alerts.list[1].kind, ALERT_ITEMS_RECEIVED);
        assert!(alerts.list[1].new);
    }

    /// GetOrCreateByType 0x00629B90: the first alert of the type is the one answered, untouched (its `New` too), and
    /// none is added (FindByType 0x00628500, then 0x00629BFF). With none of the type, a new one has the type asked
    /// (0x00629BC4) and the rest as `Alert::Alert` (0x00627DD0) leaves it, and is appended after the others (push_back
    /// 0x00629BD5) and answered. It notifies neither list, found or made, and searches and adds to `Alerts` (+0x68)
    /// alone: a queued banner of the type is not found, and the small alert is made.
    #[test]
    fn get_or_create_by_type_0x00629b90_answers_the_first_or_appends_a_fresh_one_and_notifies_nothing() {
        let mut alerts = Alerts::default();
        alerts.list.push(AlertView::of(ALERT_MONEY));
        alerts.list.push(AlertView {
            new: false,
            quest_resref: "first".into(),
            ..AlertView::of(ALERT_QUEST)
        });
        alerts.list.push(AlertView {
            quest_resref: "second".into(),
            ..AlertView::of(ALERT_QUEST)
        });
        let a = alerts.get_or_create_by_type(ALERT_QUEST);
        assert_eq!(a.quest_resref, "first");
        assert!(!a.new);
        assert_eq!(alerts.list.len(), 3);
        alerts.get_or_create_by_type(ALERT_CODEX).quest_resref = "c".into();
        assert_eq!(alerts.list.len(), 4);
        assert_eq!(
            (alerts.list[3].kind, alerts.list[3].quest_resref.as_str()),
            (ALERT_CODEX, "c")
        );
        assert_eq!((alerts.notified, alerts.uber_notified), (0, 0));

        let mut alerts = Alerts::default();
        alerts.uber_codex_alert("c", "Codex");
        alerts.get_or_create_by_type(ALERT_ABILITY);
        alerts.get_or_create_by_type(ALERT_CODEX);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!((alerts.list[0].kind, alerts.list[1].kind), (ALERT_ABILITY, ALERT_CODEX));
        assert_eq!(alerts.uber.len(), 1);
        assert_fresh_but(&alerts, "Alerts", "0", &[]);
        assert_eq!(alerts.notified, 0);
    }

    /// `Party.HideAlert` (0x0062F220 into `RemoveByType` 0x00628970): the alerts left keep their order and every field,
    /// `New` included (the erase at 0x006289C6 moves the rest down untouched).
    #[test]
    fn hide_alert_0x0062f220_leaves_the_rest_as_they_were() {
        let mut alerts = Alerts::default();
        alerts.add_tactics_slot_alert(5, 2);
        alerts.list.push(AlertView::of(ALERT_QUEST));
        alerts.add_ability_alert(CREATURE, Some(ABILITY_TYPE), true);
        alerts.list[2].new = false;
        let mut expected = alerts.list.clone();
        expected.remove(1);
        alerts.hide(ALERT_QUEST);
        assert_eq!(alerts.list.len(), 2);
        for (a, b) in expected.iter().zip(&alerts.list) {
            assert_eq!(
                (a.kind, a.object, a.amount, a.new, a.was_uber),
                (b.kind, b.object, b.amount, b.new, b.was_uber)
            );
        }
    }

    /// 0x0062F220: once a type's alert is hidden, the next add of it makes a fresh record (`New` true): FindByType no
    /// longer finds the old one.
    #[test]
    fn hide_alert_0x0062f220_lets_the_type_be_raised_again() {
        let mut alerts = Alerts::default();
        alerts.add_tactics_slot_alert(5, 2);
        alerts.list[0].new = false;
        alerts.hide(ALERT_TACTICS_SLOT);
        assert!(alerts.list.is_empty());
        alerts.add_tactics_slot_alert(6, 3);
        assert_eq!(alerts.list.len(), 1);
        let a = &alerts.list[0];
        assert!(a.new);
        assert_eq!((a.object, a.amount), (6, 3));
    }

    /// AddAbilityAlert 0x00629DC0: no record, or one of category 12 (the caller's `None`), and nothing: no alert, no
    /// notice (JZ 0x00629DD5, JZ 0x00629DE5). With no type 7 alert, a new one (New true) goes after the others
    /// (GetOrCreateByType(7), 0x00629DEC); `IntegerArg` is the record's +0x68 (0x00629E01), `ObjectID` the first
    /// argument (0x00629E13), `WasUber` the third (0x00629E26). An ability alert there is rewritten in place: none
    /// added, its `New` as the movie left it. Each alert written notifies `Alerts` once (0x00629E3F); `UberAlerts`
    /// untouched. It reads no mode: a banner hidden in the loading mode leaves its ability alert, where a quest's makes
    /// none (`hiding_while_loading_drops_only_the_quest_and_codex_alerts`).
    #[test]
    fn ability_alert_0x00629dc0_needs_a_record_and_writes_or_rewrites_the_one_alert() {
        let mut alerts = Alerts::default();
        alerts.add_ability_alert(CREATURE, None, true);
        assert!(alerts.list.is_empty());
        assert_eq!(alerts.notified, 0);
        alerts.list.push(AlertView::of(ALERT_MONEY));
        alerts.add_ability_alert(CREATURE, Some(ABILITY_TYPE), true);
        alerts.add_ability_alert(9, None, true);
        assert_eq!(alerts.list.len(), 2);
        assert!(alerts.list[1].new);
        let read = |alerts: &Alerts, f: &str| get(&[], alerts, &["Alerts", "1", f]);
        assert_eq!(read(&alerts, "Type").as_deref(), Some("7"));
        assert_eq!(read(&alerts, "IntegerArg"), Some(ABILITY_TYPE.to_string()));
        assert_eq!(read(&alerts, "ObjectID"), Some(CREATURE.to_string()));
        assert_eq!(read(&alerts, "WasUber").as_deref(), Some("1"));
        assert_eq!(alerts.notified, 1);

        assert!(set(&mut alerts, "Party.Alerts.1.New", "0"));
        alerts.add_ability_alert(CREATURE + 1, Some(ABILITY_TYPE), false);
        assert_eq!(alerts.list.len(), 2);
        let a = &alerts.list[1];
        assert!(!a.new);
        assert_eq!((a.object, a.amount, a.was_uber), (CREATURE + 1, ABILITY_TYPE, false));
        assert_eq!((alerts.notified, alerts.uber_notified), (2, 0));
    }

    /// AddTacticsSlotAlert 0x00629870 reads no game mode: where `AddMoney` makes nothing in the loading mode, the
    /// tactics slot alert is still made. With no type 6 alert, a new one (New true) goes at the end, after the others
    /// (FindByType(6) == -1 at 0x0062987B, push_back 0x006298D6); `ObjectID` (+0x68) is the follower, the first
    /// argument (0x006298B8), `IntegerArg` (+0x160) the number of tactics, the second (0x006298A5); the alert made
    /// notifies `Alerts` once (0x006298E2); `UberAlerts` untouched. With a type 6 alert there, nothing: no alert, the
    /// old one's fields kept, no notice (JNZ 0x0062987E).
    #[test]
    fn tactics_slot_alert_0x00629870_appends_one_alert_and_leaves_an_existing_one() {
        let mut alerts = Alerts::default();
        alerts.add_money(GameMode::Loading, 9);
        assert!(alerts.list.is_empty());
        alerts.list.push(AlertView::of(ALERT_MONEY));
        alerts.add_tactics_slot_alert(5, 2);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!(alerts.list[0].kind, ALERT_MONEY);
        assert!(alerts.list[1].new);
        let read = |alerts: &Alerts, f: &str| get(&[], alerts, &["Alerts", "1", f]);
        assert_eq!(read(&alerts, "Type").as_deref(), Some("6"));
        assert_eq!(read(&alerts, "ObjectID").as_deref(), Some("5"));
        assert_eq!(read(&alerts, "IntegerArg").as_deref(), Some("2"));
        assert_eq!((alerts.notified, alerts.uber_notified), (1, 0));
        alerts.add_tactics_slot_alert(6, 4);
        assert_eq!(alerts.list.len(), 2);
        assert_eq!((alerts.list[1].object, alerts.list[1].amount), (5, 2));
        assert_eq!(alerts.notified, 1);
    }

    /// `Notifications::Notifications` 0x00629520: `Alerts` (+0x68) is built from an empty vector (0x00629595),
    /// `UberAlerts` (+0x84) from an empty vector (0x006295BF) and the level-up vector (+0x58) with no element
    /// (0x00629577); neither list has told its observers anything, so each digest starts at 0, and the first notice
    /// moves `Alerts`' digest alone.
    #[test]
    fn notifications_0x00629520_start_empty_and_unnotified() {
        let mut alerts = Alerts::default();
        assert!(alerts.list.is_empty() && alerts.uber.is_empty() && alerts.level_up.is_empty());
        assert!(get(&[], &alerts, &["Alerts", "0", "Type"]).is_none());
        assert_eq!(get(&[], &alerts, &["UberAlerts"]).as_deref(), Some("0|0"));
        assert_eq!((alerts.notified, alerts.uber_notified), (0, 0));
        assert_eq!(get(&[], &alerts, &["Alerts"]).as_deref(), Some("0|"));
        alerts.add_approval_change(7, "Alistair".into(), 5);
        assert_eq!((alerts.notified, alerts.uber_notified), (1, 0));
    }
}
