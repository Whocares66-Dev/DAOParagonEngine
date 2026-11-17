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
//!   follower taking the amount and going if the sum is 0: here paragon-core's notices, taken each frame into the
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

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use daolib_sys::Creature;

use paragon_core::gui::panels::approval::*;

/// Each frame: the approval records as the world holds them, and the notices the scripts queued taken into the alerts.
pub fn refresh(
    mut world: ResMut<ScriptWorld>,
    tree: Res<SharedTree>,
    talks: Res<Talks>,
    install: Res<Install>,
    portraits: Res<crate::ui::portrait::PortraitNames>,
) {
    let notices = paragon_core::gui::interface_queues::take_approval_notices(&mut world.0);
    let items_received = paragon_core::gui::interface_queues::take_items_alert(&mut world.0);
    let level_ups = paragon_core::gui::interface_queues::take_level_up_notices(&mut world.0);
    // The gold, tactics-slot and ability commands' alerts (paragon-core `AlertRequest`), in the order raised.
    let requests = paragon_core::gui::interface_queues::take_alert_requests(&mut world.0);
    // SetPlotFlag's quest alerts and banners (paragon-core `journal_flag`), in the order raised.
    let quest_notices = std::mem::take(&mut world.0.interface.quest_notices);
    let quest_banners = std::mem::take(&mut world.0.interface.quest_banners);
    // UpdateCodexEntry's alerts (paragon-core `update_codex_entry`), in the order raised.
    let codex_updates = std::mem::take(&mut world.0.journal.codex.pending);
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
    let approvals: Vec<ApprovalView> = paragon_core::game::party::approval::approval_records(w)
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
            paragon_core::gui::AlertRequest::Money(amount) => tree.alerts.add_money(mode, amount),
            paragon_core::gui::AlertRequest::TacticsSlots { creature, gained } => {
                tree.alerts.add_tactics_slot_alert(creature, gained)
            }
            paragon_core::gui::AlertRequest::UberNotification { kind, text, icon } => {
                tree.alerts.uber_notification(kind, &text, &icon);
            }
            paragon_core::gui::AlertRequest::UberAbility {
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
