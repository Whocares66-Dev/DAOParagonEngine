//! Gifts and approval in the game's interface: the party's approval records as the movies read them (`Party.Approval`),
//! the gift the inventory gives (`GameModeController.GiftItem`), and the floating "approval changed" alert of the
//! notifications movie (`Party.Alerts`).
//!
//! What was taken from where:
//! - inventory.gfx's ActionScript (FFDec export of the install's movie): `CreatureUtils.GetApprovalInfo` walks
//!   `Party.Approval.<n>` for the selected character's id (`.ObjectID`, `.Approval`, `.Desc`); a record found is what
//!   lets a gift be given (`Item.CanGift`: the record there and the item's BaseItemID 109, bitm_base's gift). A gift is
//!   given by the item's radial menu (`RadialMenu`'s RADIAL_BUTTON_GIFT, shown for a gift in the backpack, disabled
//!   without a record) or by dropping it on the paperdoll (`PaperDoll.AcceptDrop`): both send
//!   `GameModeController.GiftItem <GUI.SelectedChar.ID> <item>`, the follower being the one selected in the party bar.
//!   The page's approval bar (`ApprovalBar`) observes `Party.Approval` and shows the change as its own floating "+N" /
//!   "-N" over the bar.
//! - The engine: GiftItemMessage is GameModeGUI's (0x00718210, DAOLib dev/message_handlers.csv), paragon-core's
//!   `gift_item`; the scripts move the item and change the approval. AdjustFollowerApproval with bNotify queues a
//!   type-8 notification on the party (party+0x330, 0x006298F0, DAOLib dev/script_commands/Party.md), a pending one for
//!   the same follower taking the amount and going if the sum is 0: here paragon-core's notices, which the rules tell
//!   as messages, read each frame by [`refresh`] into the alert list.
//! - notifications.gfx's ActionScript: `NotificationArea` observes `Party.Alerts` and rebuilds every alert on each
//!   notice (`RemoveAllChildren`), plays each new one's sound and writes `.New` 0 for it (one with `.WasUber` set is
//!   shown silent, in its "Default" frame); `Alert` writes "<LOC_APPROVAL_INCREASED with .ObjectID.Name> (+N)" (or
//!   decreased) from `.IntegerArg`, LOC_QUEST_UPDATED or LOC_QUEST_COMPLETED from `.QuestCompleted` for a quest (type
//!   1), fades after five seconds and sends `Party.HideAlert <type>`; a quest's click sends `GUI.GoToQuest
//!   <.QuestResRef> <.QuestCompleted>` first. `UberNotificationArea` observes `Party.UberAlerts`: a head whose `.New`
//!   is 1 is played (`UberAlert` reads `.Type`, `.QuestName`, `.IntegerArg`, `.CustomText`, `.CustomIcon`) and its
//!   `.New` written 0; at the banner's end it sends `Party.HideUberAlert`.
//! - The engine (paragon-alert.md, "For the port" 6 to 9; gui-16 and gui-17 for the record): the party's alert
//!   container (`Notifications`, party+0x330) holds `Alerts` (+0x68) and `UberAlerts` (+0x84), each an ordered list
//!   notified on every add, rewrite and removal; `Party.HideAlert` is `RemoveByType` (0x0062F220 → 0x00628970), the
//!   first of the type taken off.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game::party::{PartyData, approval::ApprovalRecord};
use paragon_core::gui::{
    AlertRequest, ApprovalNotice, ItemsReceived, LevelUpNotice, PartyMade, QuestBanner, QuestNotice,
};
use paragon_core::world::ActiveParty;
use paragon_core::world::codex::CodexUpdate;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::Objects;
use std::sync::{Arc, Weak};

use paragon_core::gui::panels::approval::*;

/// The notices' messages, which the rules tell and [`refresh`] reads every frame, with no run condition (a reader
/// skipped through a pause would read its backlog late).
pub(crate) fn add_notices(app: &mut App) {
    app.add_message::<PartyMade>()
        .add_message::<ApprovalNotice>()
        .add_message::<ItemsReceived>()
        .add_message::<LevelUpNotice>()
        .add_message::<AlertRequest>()
        .add_message::<QuestNotice>()
        .add_message::<QuestBanner>()
        .add_message::<CodexUpdate>();
}

/// What the rules raised for the notifications since the last frame, each kind in the order raised.
#[derive(SystemParam)]
pub(crate) struct Notices<'w, 's> {
    parties: MessageReader<'w, 's, PartyMade>,
    approvals: MessageReader<'w, 's, ApprovalNotice>,
    items: MessageReader<'w, 's, ItemsReceived>,
    level_ups: MessageReader<'w, 's, LevelUpNotice>,
    alerts: MessageReader<'w, 's, AlertRequest>,
    quests: MessageReader<'w, 's, QuestNotice>,
    banners: MessageReader<'w, 's, QuestBanner>,
    codex: MessageReader<'w, 's, CodexUpdate>,
}

/// The mode handed to the alert functions that test for the loading mode themselves (`Notifications::AddMoney`
/// 0x00629690, `AddCodexAlert` 0x00629D00), for a notice whose test was made where the rules raised it, in the mode of
/// that call (the gold commands, `update_codex_entry`): any mode but the loading one, so that the mode a frame later,
/// when [`refresh`] takes the notice, drops none and lets none through.
const RAISED_OUTSIDE_LOADING: paragon_core::gui::GameMode = paragon_core::gui::GameMode::Explore;

/// The localized name on the level-up alert can outlive several frames.
#[derive(Default)]
pub(crate) struct LevelUpName {
    strings: Option<Weak<paragon_assets::Strings>>,
    id: Option<u32>,
    text: String,
}

impl LevelUpName {
    fn localized(&mut self, id: u32, talks: &Talks) -> &str {
        let strings = talks.strings();
        let same_tables = self.strings.as_ref().map(Weak::as_ptr) == strings.as_ref().map(Arc::as_ptr);
        if !same_tables || self.id != Some(id) {
            self.text = strings
                .as_ref()
                .and_then(|strings| strings.lookup(id))
                .unwrap_or_default();
            self.strings = strings.as_ref().map(Arc::downgrade);
            self.id = Some(id);
        }
        &self.text
    }
}

/// Each frame: the approval records as the world holds them, and the notices the scripts raised taken into the alerts.
/// The rules are read, not written: the alerts are the tree's.
pub(crate) fn refresh(
    active_party: Res<ActiveParty>,
    party: Res<PartyData>,
    table: Res<Objects>,
    objects: Query<&Object>,
    mut previous: Local<Vec<ApprovalRecord>>,
    tree: Res<SharedTree>,
    talks: Res<Talks>,
    portraits: Res<crate::ui::portrait::PortraitNames>,
    mut told: Notices,
    mut level_up_name: Local<LevelUpName>,
) {
    // The follower's name (`.ObjectID.Name`), read once a notice comes.
    let object = |id: u32| table.entity(id).and_then(|entity| objects.get(entity).ok());
    let name = |id| object(id).map_or_else(String::new, |o| o.name.get_text(|id| talks.string(id)));
    let mut tree = tree.lock();
    // Before the notices are taken in: they were raised on the party the world has now, whose container a new party's
    // constructor built empty (`Tree::set_party`). A party made since the last frame is told (`PartyMade`): a load's is
    // under the id of the party it replaces, so the id alone does not show it.
    let made = told.parties.read().count() > 0;
    tree.set_party(active_party.0, made);
    if *previous != party.approval || talks.is_changed() || tree.approvals.len() != party.approval.len() {
        tree.approvals.clear();
        tree.approvals.extend(party.approval.iter().map(|r| {
            ApprovalView {
                id: r.follower,
                approval: r.approval,
                description: r
                    .description
                    .filter(|&d| d > 0)
                    .and_then(|d| talks.string(d))
                    .unwrap_or_default(),
            }
        }));
        previous.clone_from(&party.approval);
    }
    for &ApprovalNotice { follower, amount } in told.approvals.read() {
        info!("gui: approval notice {follower} {amount:+}");
        tree.alerts.add_approval_change(follower, name(follower), amount);
    }
    if !told.items.is_empty() {
        told.items.clear();
        tree.alerts.add_items_received(); // 0x00629620
    }
    for &LevelUpNotice { creature, set } in told.level_ups.read() {
        tree.alerts.set_level_up(creature, set);
    }
    // The exe's callers of the alert functions: `AddMoney` 0x00629690, `AddTacticsSlotAlert` 0x00629870 and
    // `AddUberAbilityAlert` 0x006291C0 (the portrait is the creature's string, +0x4C0). `AddMoney`'s loading-mode test
    // was made by the gold command that raised the notice, in the mode it ran in (0x00629690 is called inside SETGOLD
    // and ADDGOLD), so the mode of this later frame is not asked.
    for r in told.alerts.read() {
        match *r {
            AlertRequest::Money(amount) => tree.alerts.add_money(RAISED_OUTSIDE_LOADING, amount),
            AlertRequest::TacticsSlots { creature, gained } => tree.alerts.add_tactics_slot_alert(creature, gained),
            AlertRequest::UberNotification {
                kind,
                ref text,
                ref icon,
            } => {
                tree.alerts.uber_notification(kind, text, icon);
            }
            AlertRequest::UberAbility {
                creature,
                ability,
                name,
                ref icon,
                ability_type,
                ..
            } => {
                let text = u32::try_from(name)
                    .ok()
                    .and_then(|n| talks.string(n))
                    .unwrap_or_default();
                let portrait = portraits.0.get(&creature).map(String::as_str);
                // `AddUberAbilityAlert` 0x006291C0, called at 0x00669C12 (`AddAbility`'s third argument set)
                tree.alerts
                    .add_uber_ability_alert(creature, ability, ability_type, portrait, &text, icon); // 0x00669C12
            }
        }
    }
    // The mark's alert names its creature (`.ObjectID.Name`).
    if let Some(a) = tree.alerts.list.iter_mut().find(|a| a.kind == ALERT_LEVEL_UP) {
        let name = if let Some(o) = object(a.object) {
            match (
                o.name.text.as_deref(),
                o.name.strref.and_then(|id| u32::try_from(id).ok()),
            ) {
                (Some(text), _) => text,
                (None, Some(id)) => level_up_name.localized(id, &talks),
                (None, None) => "",
            }
        } else {
            ""
        };
        if a.name != name {
            name.clone_into(&mut a.name);
        }
    }
    // AddJournalAlert's mode test (0x00629CAE) is made with the mode SetPlotFlag raised the notice in, not the one now.
    for n in told.quests.read() {
        info!(
            "gui: quest {} {} ({})",
            if n.completed { "completed" } else { "updated" },
            n.resref,
            n.name
        );
        tree.alerts
            .journal_alert(n.mode, &n.resref, &n.name, n.completed, false); // SetPlotFlag's calls, 0x007600A0, 0x007600F0
    }
    for b in told.banners.read() {
        info!("gui: new quest {} ({}, priority {})", b.resref, b.name, b.priority);
        tree.alerts.uber_quest_alert(&b.resref, &b.name, b.priority);
    }
    // `AddCodexAlert(resref, 0)` (0x00629D00) and `AddUberCodexAlert(resref, name)` (0x006290E0).
    // `update_codex_entry` already enforces `mode != GameMode::Loading` at raise time before emitting
    // `CodexAlert::Entry`, so draining here must not re-gate on a later transition into `Loading`.
    for u in told.codex.read() {
        match u.alert {
            Some(paragon_core::world::codex::CodexAlert::Entry) => {
                tree.alerts.codex_alert(RAISED_OUTSIDE_LOADING, &u.resref, false);
            }
            Some(paragon_core::world::codex::CodexAlert::Banner) => {
                info!("gui: new codex entry {}", u.resref);
                tree.alerts
                    .uber_codex_alert(&u.resref, &talks.string(u.name).unwrap_or_default());
            }
            None => {}
        }
    }
}

/// `Party.HideUberAlert`: the banner played (`UberNotificationArea.ClearHeadAlert`) taken off, a quest's small alert in
/// its place (`Alerts::hide_uber`); `Journal::IsInCompletedPlots` (0x006EBBF0) asked of the world's journal.
pub fn hide_uber(alerts: &mut Alerts, world: &paragon_core::world::World) {
    let journal = &world.plots().journal;
    alerts.hide_uber_alert(world.game_mode_controller().mode(), |resref| {
        journal.completed.iter().any(|e| e.resref == resref)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// While the game is paused (an inventory or a party screen up: `Time<Virtual>` paused, so no fixed step runs and
    /// Bevy keeps every message written until the pause ends), an approval notice a rule raised on the paused screen
    /// (AdjustFollowerApproval with bNotify, party+0x330's type 8) shall be shown once: its alert carries the amount
    /// raised, not that amount again for each frame of the pause (a pending alert of the follower adds the amounts,
    /// 0x006298F0).
    #[test]
    fn a_notice_raised_on_a_paused_screen_is_shown_once() {
        const AMOUNT: i32 = 5;
        let mut app = App::new();
        app.add_plugins((bevy::time::TimePlugin, crate::modes::ModesPlugin))
            .init_resource::<SharedTree>()
            .init_resource::<Talks>()
            .init_resource::<crate::ui::portrait::PortraitNames>()
            .add_systems(Update, refresh);
        paragon_core::world::World::install(app.world_mut());
        add_notices(&mut app);
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        let follower = app.world().resource::<paragon_core::world::ActiveHero>().0;
        app.world_mut().write_message(ApprovalNotice {
            follower,
            amount: AMOUNT,
        });
        let shown = |app: &App| -> Vec<i32> {
            let tree = app.world().resource::<SharedTree>().lock();
            tree.alerts
                .list
                .iter()
                .filter(|a| a.kind == ALERT_APPROVAL && a.object == follower)
                .map(|a| a.amount)
                .collect()
        };
        app.update();
        assert_eq!(shown(&app), [AMOUNT], "shown in the frame raised");
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<Messages<ApprovalNotice>>().len(),
            1,
            "the pause keeps the message"
        );
        assert_eq!(shown(&app), [AMOUNT], "not shown again");
    }

    /// A save loaded while the alerts of the game played are still up (a quest's banner waiting, "Items received"
    /// shown) starts with none of them: the load makes a new party (`GameModeLoading::UpdateGameLoad` 0x006C76F0's
    /// `CCPlayer::CreateParty` 0x0069D200), whose alert container its constructor builds empty (0x00629520 at
    /// 0x0063A81E), under the id the save holds, which is the old party's own for a save of the same game. What the
    /// loaded game raises itself (its level-up mark) is shown.
    #[test]
    fn a_loaded_games_party_of_the_same_id_starts_with_no_alerts() {
        let mut app = App::new();
        app.add_plugins((bevy::time::TimePlugin, crate::modes::ModesPlugin))
            .init_resource::<SharedTree>()
            .init_resource::<Talks>()
            .init_resource::<crate::ui::portrait::PortraitNames>()
            .add_systems(Update, refresh);
        paragon_core::world::World::install(app.world_mut());
        add_notices(&mut app);
        app.update();
        let party = app.world().resource::<ActiveParty>().0;
        app.world_mut().write_message(ItemsReceived);
        app.world_mut().write_message(QuestBanner {
            resref: "pre100pt_generic".into(),
            name: "Joining the Grey Wardens".into(),
            priority: 0,
        });
        app.update();
        let counts = |app: &App| {
            let tree = app.world().resource::<SharedTree>().lock();
            (
                tree.alerts.list.len(),
                tree.alerts.uber.len(),
                tree.alerts.level_up.clone(),
            )
        };
        assert_eq!(counts(&app), (1, 1, vec![]), "the alerts of the game played");
        // The load: the save's world made beside, its party under the same id, in place of the one played.
        let mut loaded = paragon_core::world::World::default();
        assert_eq!(loaded.party(), party, "the save's party has the id of the one played");
        let hero = loaded.hero();
        loaded.tell(LevelUpNotice {
            creature: hero,
            set: true,
        });
        crate::scripting::rules::unload_module(app.world_mut(), loaded);
        assert_eq!(app.world().resource::<ActiveParty>().0, party);
        app.update();
        assert_eq!(
            counts(&app),
            (1, 0, vec![hero]),
            "only the loaded game's own level-up mark"
        );
    }

    #[test]
    fn codex_entry_alert_raised_before_loading_is_not_dropped_by_refresh() {
        use paragon_core::gui::GameMode;
        use paragon_core::world::codex::CodexAlert;

        let mut app = App::new();
        app.add_plugins((bevy::time::TimePlugin, crate::modes::ModesPlugin))
            .init_resource::<SharedTree>()
            .init_resource::<Talks>()
            .init_resource::<crate::ui::portrait::PortraitNames>()
            .add_systems(Update, refresh);
        paragon_core::world::World::install(app.world_mut());
        add_notices(&mut app);

        app.world_mut()
            .resource_mut::<NextState<GameMode>>()
            .set(GameMode::Loading);
        app.world_mut().write_message(CodexUpdate {
            resref: "cod_crt_darkspawn".into(),
            was_locked: false,
            name: 0,
            alert: Some(CodexAlert::Entry),
        });
        app.update();

        // The codex alert is the one that carries the entry's resref (`Alert::SetQuest` in `AddCodexAlert` 0x00629D00).
        let tree = app.world().resource::<SharedTree>().lock();
        assert!(
            tree.alerts.list.iter().any(|a| a.quest_resref == "cod_crt_darkspawn"),
            "an already raise-time-approved CodexAlert::Entry must survive a subsequent transition into Loading"
        );
    }

    /// `Notifications::AddMoney` (0x00629690) tests for the loading mode inside the gold command that calls it, so a
    /// notice the rules raised (outside the loading mode, the command's own test) is shown though the mode has turned
    /// to loading by the frame [`refresh`] takes it: the party's one money alert, new, with the amount.
    #[test]
    fn a_money_notice_raised_before_loading_is_not_dropped_by_refresh() {
        use paragon_core::gui::GameMode;

        const AMOUNT: i32 = 25;
        let mut app = App::new();
        app.add_plugins((bevy::time::TimePlugin, crate::modes::ModesPlugin))
            .init_resource::<SharedTree>()
            .init_resource::<Talks>()
            .init_resource::<crate::ui::portrait::PortraitNames>()
            .add_systems(Update, refresh);
        paragon_core::world::World::install(app.world_mut());
        add_notices(&mut app);

        app.world_mut()
            .resource_mut::<NextState<GameMode>>()
            .set(GameMode::Loading);
        app.world_mut().write_message(AlertRequest::Money(AMOUNT));
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameMode>>().get(),
            GameMode::Loading,
            "fixture: the mode is loading in the frame the notice is taken"
        );

        let tree = app.world().resource::<SharedTree>().lock();
        let shown: Vec<_> = tree.alerts.list.iter().map(|a| (a.amount, a.new)).collect();
        assert_eq!(shown, [(AMOUNT, true)], "the money alert, the only alert raised");
    }
}
