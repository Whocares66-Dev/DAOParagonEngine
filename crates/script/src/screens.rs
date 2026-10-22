//! The rules behind the interface screens the host shows (#146, #147, the death screen): what the engine does with
//! their messages, over the script world, so the host keeps only the screens. Each rule says where it was read; the
//! readings are lib-agent-2's of the GOG exe (DAOLib dev/GUI.md, COMBAT.md "GM_DEAD", PARTY.md) and this session's own
//! disassembly with DAOLib's `tools/daoexe.py` (addresses below), "(checked)" where the code was read and "(INFERRED)"
//! where it was not.
//!
//! # The party picker (GameModePartyPicker, game mode 12)
//!
//! The mode keeps one entry per follower it offers (0x34 bytes: the creature, its follower state at +8, a locked byte at
//! +0x10, its slot at +0x24) and four slots (+0x124, -1 for free), the count of those chosen at +0xA2.
//! - A click on a follower in the scene (SelectPartyMemberUnderCursorMessage 0x00768AE0) and a portrait's click
//!   (UnselectPartyMemberMessage 0x00767100) do nothing unless `Party.PartyPickerGUIStatus` is 2 (PP_GUI_STATUS_USE) and
//!   no modal is up; the entry must not be locked (+0x10), and acts by its state: 2 (AVAILABLE) is chosen if fewer than
//!   4 are chosen already (0x00766040: state 1, the first free slot), 1 (ACTIVE) is unchosen (0x007661B0); any other
//!   state, LOCKEDACTIVE 7 among them, nothing (checked). Remove All (ClearPartyPickerMessage 0x00767230) is the unchoose
//!   of slots 0 to 3 in turn (checked).
//! - Accept (SubmitPartyChangesMessage 0x00767060, which does nothing if the picker is closing, then 0x00766C10; checked)
//!   goes through the entries in their order. An entry in state 2 has its follower's state set to AVAILABLE (0x0063B9A0)
//!   and EVENT_TYPE_PARTYMEMBER_DROPPED (67) queued, the follower as object 0; an entry in state 1 has
//!   EVENT_TYPE_PARTYMEMBER_ADDED (66) made, put in its slot's place. Once all are gone through, the ADDED events are
//!   queued in slot order, then EVENT_TYPE_PARTYPICKER_CLOSED (71), no object. Every event is queued (0x0064ACE0, SignalEvent's
//!   unhurried path), creator and target the module, so that they are delivered at the next drain, in this order,
//!   before the GAMEMODE_CHANGE the picker's leaving queues. An entry in state 7 raises nothing. The events are raised for
//!   every entry in state 1 or 2, whether or not it changed, and whatever the status (checked).
//! - ExitPartyPickerMessage (0x00765960) hides the screen (0x22) and marks the picker closing; nothing is queued there.
//!   (INFERRED: that Escape still ends in a PARTYPICKER_CLOSED, which sp_module_ppicker_closed needs to open the world map
//!   at camp.)
//! - Not found in the exe: the code that sets a newly chosen follower ACTIVE (only the AVAILABLE call is in the accept; the
//!   scripts' ADDED handler only activates the object and sets IN_PARTY). Here (INFERRED) the accept sets it, before the
//!   events. Also not found: the entries' order (INFERRED: the pool's) and whether the hero is an entry (INFERRED: it is
//!   chosen first, locked, and raises nothing).
//!
//! # The popup's answer (GUIPopupLayer, ScriptDialogResultMessage)
//!
//! ShowPopup (0x00663810) builds a callback per button, `GUIPopupLayer.ScriptDialogResult <row> <button> <owner>`, and the
//! popup layer's handler (0x007098C0, checked) makes EVENT_TYPE_POPUP_RESULT (76): object 0 the owner, int 0 the row, int 1
//! the button, string 0 `GUIPopupLayer.InputText`, creator the main controlled creature (0x005D5CA0, INFERRED the hero),
//! target the module, and delivers it **at once** (0x0064AD80, SignalEvent's bProcessImmediate path: the target's script
//! runs before the handler returns), then tells the GUI system the box is done. [`popup_result`] makes the event; the host
//! runs it on the module.
//!
//! # The death screen (GameModeDead, game mode 2)
//!
//! Saving is off in the mode (the base enter sets `SaveLoadProxy`+0x58 to 0 because the mode's +0x68 is 1): [`saving_allowed`].
//! DeathResurrectPartyMessage (0x0076E400, checked) queues EVENT_TYPE_DEATH_RES_PARTY (61), creator and target the module,
//! object 0 the player's creature (0x00694990), and nothing at all without one ([`death_resurrect`]). Nothing clears
//! `Party.CapturedOnDeath`: its only setter (0x0062EBA0) is called by ShowDeathScreen alone, and neither that handler nor
//! the mode's leave (0x0076E2D0) writes it, so it stays what ShowDeathScreen last gave it.

use crate::events::{EventData, Queued};
use crate::party::{ACTIVE, AVAILABLE, LOCKED_ACTIVE};
use crate::value::OBJECT_INVALID;
use crate::world::World;

/// GM_DEAD and GM_PARTYPICKER.
pub const GM_DEAD: i32 = 2;
pub const GM_PARTYPICKER: i32 = 12;
/// PP_GUI_STATUS_USE: the picker may change the party.
pub const PP_GUI_STATUS_USE: i32 = 2;
/// The party's size, the hero and three, and the picker's four slots.
pub const PICKER_MOST: usize = 4;

/// EVENT_TYPE_PARTYMEMBER_ADDED, _DROPPED, _PARTYPICKER_CLOSED and _PARTYPICKER_INIT.
pub const PARTYMEMBER_ADDED: i32 = 66;
pub const PARTYMEMBER_DROPPED: i32 = 67;
pub const PARTYPICKER_CLOSED: i32 = 71;
pub const PARTYPICKER_INIT: i32 = 104;
/// EVENT_TYPE_POPUP_RESULT and EVENT_TYPE_DEATH_RES_PARTY.
pub const POPUP_RESULT: i32 = 76;
pub const DEATH_RES_PARTY: i32 = 61;

fn follower_state(world: &World, o: u32) -> i32 {
    world
        .get(o)
        .and_then(|o| o.state.get("follower_state"))
        .copied()
        .unwrap_or(0)
}

/// The followers the picker offers, in the pool's order: those ACTIVE (1), AVAILABLE (2) or LOCKEDACTIVE (7). UNAVAILABLE and
/// SUSPENDED ones are left out (INFERRED: the accept acts on states 1 and 2 only, and the scenes' animation treats 1 and 7 as in
/// the party). The hero is not among them.
pub fn picker_offered(world: &World) -> Vec<u32> {
    let hero = world.hero();
    crate::party::pool(world)
        .into_iter()
        .filter(|&o| o != hero && matches!(follower_state(world, o), ACTIVE | AVAILABLE | LOCKED_ACTIVE))
        .collect()
}

/// Who is chosen as the picker opens, in order (the hero first, then the party's followers up to four in all), and who is
/// locked (the hero, and every follower LOCKEDACTIVE; INFERRED, the exe's locked byte not traced to its setter).
pub fn picker_start(world: &World) -> (Vec<u32>, Vec<u32>) {
    let hero = world.hero();
    let mut chosen = vec![hero];
    let mut locked = vec![hero];
    for o in crate::party::members_in_order(world) {
        if o != hero && chosen.len() < PICKER_MOST && matches!(follower_state(world, o), ACTIVE | LOCKED_ACTIVE) {
            chosen.push(o);
        }
        if o != hero && follower_state(world, o) == LOCKED_ACTIVE {
            locked.push(o);
        }
    }
    (chosen, locked)
}

/// A follower clicked: out if chosen (unless locked), in if there is room; only while the status is USE. True where the
/// choice changed.
pub fn picker_toggle(chosen: &mut Vec<u32>, locked: &[u32], offered: &[u32], status: i32, who: u32) -> bool {
    if status != PP_GUI_STATUS_USE || locked.contains(&who) {
        return false;
    }
    if let Some(at) = chosen.iter().position(|&c| c == who) {
        chosen.remove(at);
        true
    } else if offered.contains(&who) && chosen.len() < PICKER_MOST {
        chosen.push(who);
        true
    } else {
        false
    }
}

/// A portrait's click (UnselectPartyMember `slot`): the one in that slot, unless locked.
pub fn picker_unselect_slot(chosen: &mut Vec<u32>, locked: &[u32], status: i32, slot: usize) -> bool {
    match chosen.get(slot).copied() {
        Some(who) => picker_toggle(chosen, locked, &[], status, who),
        None => false,
    }
}

/// Remove All: the unchoose of slots 0 to 3 in turn, the locked staying.
pub fn picker_clear(chosen: &mut Vec<u32>, locked: &[u32], status: i32) {
    for _ in 0..PICKER_MOST {
        // Slot 0 each time: the portraits close up as one goes (a locked one at the front is stepped over).
        let at = chosen.iter().position(|c| !locked.contains(c));
        match at {
            Some(slot) => {
                picker_unselect_slot(chosen, locked, status, slot);
            }
            None => break,
        }
    }
}

fn queue_event(world: &mut World, kind: i32, object: Option<u32>) {
    let module = world.module();
    let mut e = EventData::new(kind);
    e.creator = module;
    e.target = module;
    e.objects = object.into_iter().collect();
    let at = world.now;
    world.queue(Queued {
        at,
        event: e,
        script: None,
    });
}

/// Accept (0x00766C10): the choice put on the party. Each offered follower not chosen is AVAILABLE and DROPPED; each chosen
/// follower (but the locked) is ACTIVE and ADDED, in the choice's order; then PARTYPICKER_CLOSED. All queued, in that order.
pub fn picker_submit(world: &mut World, chosen: &[u32]) {
    let offered = picker_offered(world);
    for &o in &offered {
        if follower_state(world, o) != LOCKED_ACTIVE && !chosen.contains(&o) {
            crate::party::set_follower_state(world, o, AVAILABLE);
            queue_event(world, PARTYMEMBER_DROPPED, Some(o));
        }
    }
    for &o in chosen {
        if offered.contains(&o) && follower_state(world, o) != LOCKED_ACTIVE {
            // (INFERRED: the exe's accept has no call that makes a newly chosen follower ACTIVE.)
            if follower_state(world, o) != ACTIVE {
                crate::party::set_follower_state(world, o, ACTIVE);
            }
            queue_event(world, PARTYMEMBER_ADDED, Some(o));
        }
    }
    queue_event(world, PARTYPICKER_CLOSED, None);
}

/// Escape (ExitPartyPickerMessage): the picker closed with the party as it was, PARTYPICKER_CLOSED raised (INFERRED).
pub fn picker_exit(world: &mut World) {
    queue_event(world, PARTYPICKER_CLOSED, None);
}

/// A script box's button (the popup layer's ScriptDialogResultMessage handler, 0x007098C0): EVENT_TYPE_POPUP_RESULT for the
/// module, delivered at once by the host (`event_now`), not queued.
pub fn popup_result(world: &World, owner: u32, row: i32, button: i32, input: &str) -> EventData {
    let module = world.module();
    let mut e = EventData::new(POPUP_RESULT);
    e.creator = crate::party::controlled(world);
    e.target = module;
    e.objects = vec![owner];
    e.ints = vec![row, button];
    e.strings = vec![input.to_owned()];
    e
}

/// Whether the game may be saved: not in GM_DEAD (the mode turns saving off as it is entered, 0x0076E0F0).
pub fn saving_allowed(world: &World) -> bool {
    world.interface.game_mode != GM_DEAD
}

/// Captured's OK (DeathResurrectPartyMessage, 0x0076E400): DEATH_RES_PARTY queued for the module, the player's creature
/// object 0; true where it was queued. Only the death mode answers the message.
pub fn death_resurrect(world: &mut World) -> bool {
    if world.interface.game_mode != GM_DEAD {
        return false;
    }
    let hero = world.hero();
    if hero == OBJECT_INVALID || world.get(hero).is_none() {
        return false;
    }
    queue_event(world, DEATH_RES_PARTY, Some(hero));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ObjectType;

    fn follower(world: &mut World, tag: &str, state: i32) -> u32 {
        let area = world.module();
        let o = world.add(ObjectType::Creature, tag, tag, area, [0.0; 3]);
        crate::party::set_follower_state(world, o, state);
        o
    }

    fn scene() -> (World, u32, [u32; 5]) {
        let mut w = World::default();
        let hero = w.hero();
        let alistair = follower(&mut w, "alistair", LOCKED_ACTIVE);
        let morrigan = follower(&mut w, "morrigan", ACTIVE);
        let leliana = follower(&mut w, "leliana", AVAILABLE);
        let sten = follower(&mut w, "sten", AVAILABLE);
        let jowan = follower(&mut w, "jowan", 3);
        (w, hero, [alistair, morrigan, leliana, sten, jowan])
    }

    fn events(w: &mut World) -> Vec<(i32, Vec<u32>)> {
        w.pending_events()
            .into_iter()
            .map(|(_, q)| (q.event.kind, q.event.objects.clone()))
            .collect()
    }

    #[test]
    fn the_picker_offers_the_active_available_and_locked_and_locks_the_hero_and_the_locked() {
        let (w, hero, [alistair, morrigan, leliana, sten, jowan]) = scene();
        let offered = picker_offered(&w);
        assert!(offered.contains(&leliana) && offered.contains(&sten) && offered.contains(&morrigan));
        assert!(!offered.contains(&jowan) && !offered.contains(&hero));
        let (chosen, locked) = picker_start(&w);
        assert_eq!(chosen[0], hero);
        assert!(chosen.contains(&alistair) && chosen.contains(&morrigan) && !chosen.contains(&leliana));
        assert_eq!(locked, [hero, alistair]);
    }

    #[test]
    fn a_click_toggles_unless_locked_full_or_read_only() {
        let (w, hero, [alistair, morrigan, leliana, sten, _]) = scene();
        let offered = picker_offered(&w);
        let (mut chosen, locked) = picker_start(&w);
        assert!(!picker_toggle(&mut chosen, &locked, &offered, 2, alistair));
        assert!(!picker_toggle(&mut chosen, &locked, &offered, 2, hero));
        // Read only: nothing changes.
        assert!(!picker_toggle(&mut chosen, &locked, &offered, 1, morrigan));
        assert!(picker_toggle(&mut chosen, &locked, &offered, 2, morrigan));
        assert!(!chosen.contains(&morrigan));
        assert!(picker_toggle(&mut chosen, &locked, &offered, 2, leliana));
        assert!(picker_toggle(&mut chosen, &locked, &offered, 2, morrigan));
        // Four are the most.
        assert_eq!(chosen.len(), 4);
        assert!(!picker_toggle(&mut chosen, &locked, &offered, 2, sten));
        // A portrait's click, and Remove All leaving the hero and the locked.
        assert!(picker_unselect_slot(&mut chosen, &locked, 2, 2));
        picker_clear(&mut chosen, &locked, 2);
        assert_eq!(chosen, [hero, alistair]);
    }

    #[test]
    fn accept_drops_then_adds_then_closes_in_order_and_sets_the_states() {
        let (mut w, hero, [alistair, morrigan, leliana, sten, jowan]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        let offered = picker_offered(&w);
        picker_toggle(&mut chosen, &locked, &offered, 2, morrigan);
        picker_toggle(&mut chosen, &locked, &offered, 2, leliana);
        assert_eq!(chosen, [hero, alistair, leliana]);
        picker_submit(&mut w, &chosen);
        assert_eq!(follower_state(&w, leliana), ACTIVE);
        assert_eq!(follower_state(&w, morrigan), AVAILABLE);
        assert_eq!(follower_state(&w, alistair), LOCKED_ACTIVE);
        assert_eq!(follower_state(&w, jowan), 3);
        // DROPPED for each left out (Morrigan, Sten: every one, changed or not), ADDED for the chosen but the locked, CLOSED.
        assert_eq!(
            events(&mut w),
            [
                (PARTYMEMBER_DROPPED, vec![morrigan]),
                (PARTYMEMBER_DROPPED, vec![sten]),
                (PARTYMEMBER_ADDED, vec![leliana]),
                (PARTYPICKER_CLOSED, vec![]),
            ]
        );
        let module = w.module();
        assert!(
            w.pending_events()
                .iter()
                .all(|(to, q)| *to == module && q.event.creator == module)
        );
    }

    #[test]
    fn a_popup_answer_is_an_event_for_the_module_from_the_controlled_creature() {
        let (w, hero, _) = scene();
        let owner = w.module();
        let e = popup_result(&w, owner, 1, 2, "Barkspawn");
        assert_eq!((e.kind, e.target, e.creator), (POPUP_RESULT, w.module(), hero));
        assert_eq!(
            (e.objects, e.ints, e.strings),
            (vec![owner], vec![1, 2], vec!["Barkspawn".to_owned()])
        );
    }

    #[test]
    fn the_dead_cannot_save_and_the_resurrection_is_asked_of_the_module_with_the_hero() {
        let (mut w, hero, _) = scene();
        assert!(saving_allowed(&w));
        assert!(!death_resurrect(&mut w));
        w.interface.game_mode = GM_DEAD;
        assert!(!saving_allowed(&w));
        assert!(death_resurrect(&mut w));
        assert_eq!(events(&mut w), [(DEATH_RES_PARTY, vec![hero])]);
    }
}
