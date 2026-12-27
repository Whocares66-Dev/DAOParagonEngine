//! Alert records, list storage, and immediate notifications.

use crate::gui::GameMode;
use std::collections::VecDeque;

/// The alert type of a quest's update or completion, and of the new-quest banner (Alert.as's ALERT_QUEST).
pub(super) const ALERT_QUEST: i32 = 1;

/// The alert type of a codex entry's update and of its banner (`AddCodexAlert` 0x00629D00, `AddUberCodexAlert`
/// 0x006290E0).
pub(super) const ALERT_CODEX: i32 = 2;

/// The alert type of an approval change (Alert.as's ALERT_APPROVAL).
pub const ALERT_APPROVAL: i32 = 8;

/// The alert type of a level-up mark (`Notifications::SetLevelUp` 0x00629770: `FindByType(4)`).
pub const ALERT_LEVEL_UP: i32 = 4;

/// The alert type of items received (Alert.as's 3: notifications.gfx shows LOC_ITEMS_RECEIVED itself), raised as the
/// add-ins' list scripts hand their items over (DAOLib dev/LOAD_EVENTS.md "The add-ins' list scripts (PRCSCR)").
pub(super) const ALERT_ITEMS_RECEIVED: i32 = 3;

/// The alert types the other `Notifications::Add*` functions make (the type is the Alert's first member, +0x58): 5
/// money (`AddMoney` 0x00629690), 6 a tactics slot gained (`AddTacticsSlotAlert` 0x00629870), 7 an ability learned
/// (`AddAbilityAlert` 0x00629DC0, `AddUberAbilityAlert` 0x006291C0). The screenshot's 0 (`AddScreenshotAlert`
/// 0x00629C20), the offer's 9 (`AddOfferAlert` 0x00629AB0) and the connection lost's 12 (`AddConnectionLostAlert`
/// 0x00629B20) are not made: their only callers, the online options' TakeScreenshot, the DLC store's
/// `OfferManager::Update` and the login screen, are not needed (dev/ledger_notes.csv).
pub(super) const ALERT_MONEY: i32 = 5;
pub(super) const ALERT_TACTICS_SLOT: i32 = 6;
pub(super) const ALERT_ABILITY: i32 = 7;
/// 10 an area unlocked (`ShowAreaUnlockedNotification`), 11 a specialization unlocked (`ShowSpecUnlockedNotification`).
pub const ALERT_AREA_UNLOCKED: i32 = 10;
pub const ALERT_SPEC_UNLOCKED: i32 = 11;

/// One of the party's alerts (`Party.Alerts.<n>` or `Party.UberAlerts.<n>`): the engine's `Alert` record (0x180 bytes,
/// `Alert::Alert` 0x00627DD0), of whose eleven members these are the ones Paragon raises.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
    fn find_by_type(&self, kind: i32) -> Option<usize> {
        self.list.iter().position(|a| a.kind == kind)
    }

    /// `Alerts` notified (the list's slot +0x24, as at 0x00629CF8).
    pub(super) fn notify(&mut self) {
        self.notified = self.notified.wrapping_add(1);
    }

    /// `UberAlerts` notified (0x006290BD).
    pub(super) fn notify_uber(&mut self) {
        self.uber_notified = self.uber_notified.wrapping_add(1);
    }

    pub(super) fn push_uber(&mut self, alert: AlertView) {
        self.uber.push_back(alert);
        self.notify_uber();
    }

    /// `Notifications::GetOrCreateByType` (0x00629B90): the first alert of the type in `Alerts` (`FindByType`
    /// 0x00628500), left as it is; else a new one of the type (`New` true, as `Alert::Alert` 0x00627DD0 makes it)
    /// appended (0x00629BD5). The list is not notified here: each caller notifies once it has written the alert.
    pub(super) fn get_or_create_by_type(&mut self, kind: i32) -> &mut AlertView {
        let at = if let Some(at) = self.find_by_type(kind) {
            at
        } else {
            self.list.push(AlertView::of(kind));
            self.list.len() - 1
        };
        &mut self.list[at]
    }

    /// `Party.HideAlert <type>` (`RemoveByType` 0x00628970, from 0x0062F220): the first alert of the type goes, the
    /// list notified.
    pub fn hide(&mut self, kind: i32) {
        if let Some(at) = self.find_by_type(kind) {
            self.list.remove(at);
            self.notify();
        }
    }

    /// `GUI.RemoveAlert <index>` of the console's notifications.gfx, sent once Back has opened what the alert is about.
    /// The other kinds have already gone by the `Party.HideAlert` sent with it, the next alert standing at their
    /// index: only a level-up alert is still there to remove (inferred, #169: the PC exe has no such message).
    pub fn remove_opened(&mut self, index: usize) {
        if self.list.get(index).is_some_and(|a| a.kind == ALERT_LEVEL_UP) {
            self.list.remove(index);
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
            if self.find_by_type(ALERT_LEVEL_UP).is_none() {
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
        let at = if let Some(at) = self.find_by_type(ALERT_MONEY) {
            at
        } else {
            self.list.push(AlertView::of(ALERT_MONEY));
            self.notify();
            self.list.len() - 1
        };
        self.list[at].new = true;
        self.list[at].amount = amount;
        self.notify();
    }

    /// `Notifications::AddTacticsSlotAlert` (0x00629870, no mode test): only when there is no type 6 alert, a new one
    /// with the follower as its `ObjectID` and the number of tactics as its `IntegerArg`, the list notified.
    pub fn add_tactics_slot_alert(&mut self, follower: u32, tactics: i32) {
        if self.find_by_type(ALERT_TACTICS_SLOT).is_some() {
            return;
        }
        self.list.push(AlertView {
            object: follower,
            amount: tactics,
            ..AlertView::of(ALERT_TACTICS_SLOT)
        });
        self.notify();
    }

    /// `Notifications::AddAbilityAlert` (0x00629DC0; creature, ability, flag; no mode test): the ability's
    /// `GuiAbilityRecords` record (0x0062C730) must exist and its category (+0x1B8) not be 12 (`record` is None
    /// otherwise, and nothing happens); the party's one type 7 alert (made if none) is given the record's +0x68 value
    /// as `IntegerArg`, the creature as `ObjectID` and the flag as `WasUber`, and the list notified.
    pub(super) fn add_ability_alert(&mut self, creature: u32, record: Option<i32>, flag: bool) {
        let Some(value) = record else { return };
        let a = self.get_or_create_by_type(ALERT_ABILITY);
        a.amount = value;
        a.object = creature;
        a.was_uber = flag;
        self.notify();
    }

    /// `Notifications::AddItemsReceived` (0x00629620): only when there is no type 3 alert (`FindByType(3)` 0x00628500),
    /// a new one with its type set and nothing else (`ObjectID` left 0xFFFFFFFF as `Alert::Alert` makes it), the list
    /// notified (its slot 0x24, 0x0062967E). Its loading-mode test (GM_LOADING 9, 0x0062962F) is made where the add
    /// raises it (`add_item`, [`crate::gui::ItemsReceived`] told), in the mode of the add.
    pub fn add_items_received(&mut self) {
        if self.find_by_type(ALERT_ITEMS_RECEIVED).is_none() {
            self.list.push(AlertView::of(ALERT_ITEMS_RECEIVED));
            self.notify();
        }
    }
}
