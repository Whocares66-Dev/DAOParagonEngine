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
//! - The engine: GiftItemMessage is GameModeGUI's (0x00718210, DAOLib dev/message_handlers.csv), paragon-core's
//!   `gift_item`; the scripts move the item and change the approval. AdjustFollowerApproval with bNotify queues a type-8
//!   notification on the party (party+0x330, 0x006298F0, DAOLib dev/script_commands/Party.md), a pending one for the same
//!   follower taking the amount and going if the sum is 0: here paragon-core's notices, read each frame as messages
//!   (relayed from the world's lists just before [`refresh`], crate::boundary) into the alert list.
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

use crate::boundary::relay;
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::gui::interface_queues;
use paragon_core::gui::{AlertRequest, ApprovalNotice, ItemsReceived, LevelUpNotice, QuestBanner, QuestNotice};
use paragon_core::world::codex::CodexUpdate;
use paragon_formats::template::Template;

use paragon_core::gui::panels::approval::*;

/// The relays of the notices [`refresh`] reads, each from its list of the world's, run just before it: a notice raised
/// before them in the frame is shown in that frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct NoticesTold;

/// The notices' messages and their relays ([`NoticesTold`], before [`refresh`], which reads them every frame).
pub(crate) fn add_notices(app: &mut App) {
    app.add_message::<ApprovalNotice>()
        .add_message::<ItemsReceived>()
        .add_message::<LevelUpNotice>()
        .add_message::<AlertRequest>()
        .add_message::<QuestNotice>()
        .add_message::<QuestBanner>()
        .add_message::<CodexUpdate>()
        .configure_sets(Update, NoticesTold.before(refresh))
        .add_systems(
            Update,
            (
                relay(approval_notices),
                relay(items_received),
                relay(level_up_notices),
                relay(interface_queues::take_alert_requests),
                relay(quest_notices),
                relay(quest_banners),
                relay(codex_updates),
            )
                .chain()
                .in_set(NoticesTold),
        );
}

/// AdjustFollowerApproval's notices (`Interface::approval_notices`), taken.
fn approval_notices(world: &mut paragon_core::world::WorldState) -> Vec<ApprovalNotice> {
    interface_queues::take_approval_notices(world)
        .into_iter()
        .map(|(follower, amount)| ApprovalNotice { follower, amount })
        .collect()
}

/// The party's "Items received" alert (`Interface::items_alert`), taken: one message where it was raised.
fn items_received(world: &mut paragon_core::world::WorldState) -> Vec<ItemsReceived> {
    if interface_queues::take_items_alert(world) {
        vec![ItemsReceived]
    } else {
        Vec::new()
    }
}

/// `Notifications::SetLevelUp`'s marks (`Interface::level_up_notices`), taken.
fn level_up_notices(world: &mut paragon_core::world::WorldState) -> Vec<LevelUpNotice> {
    interface_queues::take_level_up_notices(world)
        .into_iter()
        .map(|(creature, set)| LevelUpNotice { creature, set })
        .collect()
}

/// SetPlotFlag's quest alerts (`Interface::quest_notices`), taken.
fn quest_notices(world: &mut paragon_core::world::WorldState) -> Vec<QuestNotice> {
    std::mem::take(&mut world.interface.quest_notices)
}

/// SetPlotFlag's new-quest banners (`Interface::quest_banners`), taken.
fn quest_banners(world: &mut paragon_core::world::WorldState) -> Vec<QuestBanner> {
    std::mem::take(&mut world.interface.quest_banners).into()
}

/// UpdateCodexEntry's alerts (`Codex::pending`), taken.
fn codex_updates(world: &mut paragon_core::world::WorldState) -> Vec<CodexUpdate> {
    std::mem::take(&mut world.journal.codex.pending)
}

/// What the rules raised for the notifications since the last frame, each kind in the order raised.
#[derive(SystemParam)]
pub(crate) struct Notices<'w, 's> {
    approvals: MessageReader<'w, 's, ApprovalNotice>,
    items: MessageReader<'w, 's, ItemsReceived>,
    level_ups: MessageReader<'w, 's, LevelUpNotice>,
    alerts: MessageReader<'w, 's, AlertRequest>,
    quests: MessageReader<'w, 's, QuestNotice>,
    banners: MessageReader<'w, 's, QuestBanner>,
    codex: MessageReader<'w, 's, CodexUpdate>,
}

/// Each frame: the approval records as the world holds them, and the notices the scripts raised taken into the alerts. The
/// rules are read, not written: the alerts are the tree's.
pub fn refresh(
    world: &World,
    tree: Res<SharedTree>,
    talks: Res<Talks>,
    install: Res<Install>,
    portraits: Res<crate::ui::portrait::PortraitNames>,
    mut told: Notices,
) {
    // The notices, read every frame (nearly always none), each kind in the order raised. The items' alert is one at a time
    // (0x00628500(3)): any message of it raises it.
    let notices: Vec<(u32, i32)> = told.approvals.read().map(|n| (n.follower, n.amount)).collect();
    let items_received = told.items.read().count() > 0;
    let level_ups: Vec<(u32, bool)> = told.level_ups.read().map(|n| (n.creature, n.set)).collect();
    // The gold, tactics-slot and ability commands' alerts (paragon-core `AlertRequest`), in the order raised.
    let requests: Vec<AlertRequest> = told.alerts.read().cloned().collect();
    // SetPlotFlag's quest alerts and banners (paragon-core `journal_flag`), in the order raised.
    let quest_notices: Vec<QuestNotice> = told.quests.read().cloned().collect();
    let quest_banners: Vec<QuestBanner> = told.banners.read().cloned().collect();
    // UpdateCodexEntry's alerts (paragon-core `update_codex_entry`), in the order raised.
    let codex_updates: Vec<CodexUpdate> = told.codex.read().cloned().collect();
    let w = rules::rules(world);
    // The follower's name (`.ObjectID.Name`): the scripts' (SetName), else its template's (.utc LocName, a string
    // reference), else its tag. Read once a notice comes.
    let name = |id: u32| {
        let Some(o) = w.get(id) else { return String::new() };
        o.name
            .text
            .as_ref()
            .cloned()
            .or_else(|| {
                let bytes = install.0.read(&format!("{}.utc", o.resref)).ok()?;
                talks.text_of(Template::parse(&bytes).ok()?.creature().loc_name())
            })
            .unwrap_or_else(|| o.tag.clone())
    };
    let approvals: Vec<ApprovalView> = paragon_core::game::party::approval::approval_records(w)
        .iter()
        .map(|r| ApprovalView {
            id: r.follower,
            approval: r.approval,
            // The record's own description (its strref, kept through saves since #161).
            description: r
                .description
                .filter(|&d| d > 0)
                .and_then(|d| talks.string(d))
                .unwrap_or_default(),
        })
        .collect();
    let mut tree = tree.0.lock().unwrap();
    // Before the notices are taken in: they were raised on the party the world has now, whose container a new party's
    // constructor built empty (`Tree::set_party`).
    tree.set_party(w.party());
    tree.approvals = approvals;
    for (follower, amount) in notices {
        info!("gui: approval notice {follower} {amount:+}");
        tree.alerts.add_approval_change(follower, name(follower), amount);
    }
    if items_received {
        tree.alerts.add_items_received(); // 0x00629620
    }
    for (creature, set) in level_ups {
        tree.alerts.set_level_up(creature, set);
    }
    // The exe's callers of the alert functions: `AddMoney` 0x00629690, `AddTacticsSlotAlert` 0x00629870 and
    // `AddUberAbilityAlert` 0x006291C0 (the portrait is the creature's string, +0x4C0).
    let mode = w.game_mode_controller.mode();
    for r in requests {
        match r {
            AlertRequest::Money(amount) => tree.alerts.add_money(mode, amount),
            AlertRequest::TacticsSlots { creature, gained } => tree.alerts.add_tactics_slot_alert(creature, gained),
            AlertRequest::UberNotification { kind, text, icon } => {
                tree.alerts.uber_notification(kind, &text, &icon);
            }
            AlertRequest::UberAbility {
                creature,
                ability,
                name,
                icon,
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
                    .add_uber_ability_alert(creature, ability, ability_type, portrait, &text, &icon); // 0x00669C12
            }
        }
    }
    // The mark's alert names its creature (`.ObjectID.Name`).
    if let Some(a) = tree.alerts.list.iter_mut().find(|a| a.kind == ALERT_LEVEL_UP) {
        a.name = name(a.object);
    }
    // AddJournalAlert's mode test (0x00629CAE) is made with the mode SetPlotFlag raised the notice in, not the one now.
    for n in quest_notices {
        info!(
            "gui: quest {} {} ({})",
            if n.completed { "completed" } else { "updated" },
            n.resref,
            n.name
        );
        tree.alerts
            .journal_alert(n.mode, &n.resref, &n.name, n.completed, false); // SetPlotFlag's calls, 0x007600A0, 0x007600F0
    }
    for b in quest_banners {
        info!("gui: new quest {} ({}, priority {})", b.resref, b.name, b.priority);
        tree.alerts.uber_quest_alert(&b.resref, &b.name, b.priority);
    }
    // `AddCodexAlert(resref, 0)` (0x00629D00) and `AddUberCodexAlert(resref, name)` (0x006290E0).
    for u in codex_updates {
        match u.alert {
            Some(paragon_core::world::codex::CodexAlert::Entry) => tree.alerts.codex_alert(mode, &u.resref, false),
            Some(paragon_core::world::codex::CodexAlert::Banner) => {
                info!("gui: new codex entry {}", u.resref);
                tree.alerts
                    .uber_codex_alert(&u.resref, &talks.string(u.name).unwrap_or_default());
            }
            None => {}
        }
    }
}

/// `Party.HideUberAlert`: the banner played (`UberNotificationArea.ClearHeadAlert`) taken off, a quest's small alert in its
/// place (`Alerts::hide_uber`); `Journal::IsInCompletedPlots` (0x006EBBF0) asked of the world's journal.
pub fn hide_uber(alerts: &mut Alerts, world: &paragon_core::world::World) {
    let journal = &world.journal;
    alerts.hide_uber_alert(world.game_mode_controller.mode(), |resref| {
        journal.completed.iter().any(|e| e.resref == resref)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// While the game is paused (an inventory or a party screen up: `Time<Virtual>` paused, so no fixed step runs and Bevy
    /// keeps every message written until the pause ends), an approval notice a rule raised on the paused screen
    /// (AdjustFollowerApproval with bNotify, party+0x330's type 8) shall be shown once: its alert carries the amount raised,
    /// not that amount again for each frame of the pause (a pending alert of the follower adds the amounts, 0x006298F0).
    #[test]
    fn a_notice_raised_on_a_paused_screen_is_shown_once() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        const AMOUNT: i32 = 5;
        let mut app = App::new();
        app.add_plugins(bevy::time::TimePlugin)
            .init_resource::<SharedTree>()
            .init_resource::<Talks>()
            .insert_resource(Install(install))
            .init_resource::<crate::ui::portrait::PortraitNames>()
            .add_systems(Update, refresh);
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        add_notices(&mut app);
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        let follower = {
            let world = rules::rules_mut(app.world_mut());
            let follower = world.hero();
            world.interface.approval_notices.push((follower, AMOUNT));
            follower
        };
        let shown = |app: &App| -> Vec<i32> {
            let tree = app.world().resource::<SharedTree>().0.lock().unwrap();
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
}
