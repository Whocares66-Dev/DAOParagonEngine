//! Journal and codex notifications, and the banner queue.

use super::alerts::{ALERT_ABILITY, ALERT_CODEX, ALERT_QUEST, AlertView, Alerts};
use crate::gui::GameMode;

impl AlertView {
    /// `Alert::SetQuest` (0x00627D50).
    fn set_quest(&mut self, resref: &str, name: &str, completed: bool) {
        resref.clone_into(&mut self.quest_resref);
        name.clone_into(&mut self.quest_name);
        self.quest_completed = completed;
    }
}

impl Alerts {
    /// `PartyAlerts::AddJournalAlert` (0x00629CA0): nothing in the loading mode (GM_LOADING 9, 0x00629CAE); else the
    /// party's one alert of type 1 (`GetOrCreateByType(1)` 0x00629B90: the first found, else a new one appended, `New`
    /// true only then), rewritten in place by `Alert::SetQuest` (0x00627D50, called at 0x00629CD4) and `WasUber`
    /// (0x00629CED), and the list notified (0x00629CF8).
    pub fn journal_alert(&mut self, mode: GameMode, resref: &str, name: &str, completed: bool, was_uber: bool) {
        if mode == GameMode::Loading {
            return;
        }
        let a = self.get_or_create_by_type(ALERT_QUEST);
        a.set_quest(resref, name, completed);
        a.was_uber = was_uber;
        self.notify();
    }

    /// `PartyAlerts::AddUberQuestAlert` (0x00628FE0): a new record (not pooled, not deduplicated, no mode test) of type
    /// 1 with the quest, `QuestCompleted` 0 (0x00629083) and `IntegerArg` the priority (0x0062909B), appended to
    /// `UberAlerts` (0x006290B1) and notified (0x006290BD).
    pub fn uber_quest_alert(&mut self, resref: &str, name: &str, priority: i32) {
        self.push_uber(AlertView {
            quest_resref: resref.to_owned(),
            quest_name: name.to_owned(),
            amount: priority,
            ..AlertView::of(ALERT_QUEST)
        });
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
        a.set_quest(resref, "", false);
        a.was_uber = was_uber;
        self.notify();
    }

    /// `Notifications::AddUberCodexAlert` (0x006290E0): a new record of type 2, the entry's resref (+0xA0) and its
    /// name's text (+0xC8), not completed (+0xF0 = 0), appended to `UberAlerts` and notified; no mode test.
    pub fn uber_codex_alert(&mut self, resref: &str, name: &str) {
        self.push_uber(AlertView {
            quest_resref: resref.to_owned(),
            quest_name: name.to_owned(),
            ..AlertView::of(ALERT_CODEX)
        });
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
        self.push_uber(AlertView {
            object: creature,
            amount: ability,
            ability_type,
            portrait: portrait.unwrap_or_default().to_owned(),
            custom_text: name.to_owned(),
            custom_icon: icon.to_owned(),
            ..AlertView::of(ALERT_ABILITY)
        });
    }

    /// A new alert of a type with a custom text and icon at the end of `UberAlerts` (+0x84), the uber list notified:
    /// the unlocked specialization's (type 11, `ForScript_ShowSpecUnlockedNotification` 0x00628E10) and area's (type
    /// 10, `ForScript_ShowAreaUnlockedNotification` 0x00629360), `CustomText` (+0x100) and `CustomIcon` (+0x128) set.
    pub fn uber_notification(&mut self, kind: i32, text: &str, icon: &str) {
        self.push_uber(AlertView {
            custom_text: text.to_owned(),
            custom_icon: icon.to_owned(),
            ..AlertView::of(kind)
        });
    }
}
