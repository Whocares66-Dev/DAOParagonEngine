use super::*;
use crate::scripting::events::Queued;
use crate::world::{World, codex::Codex};

/// A world with one entry `cod_a` (name 10) in codex group 1.
fn world_with_entry() -> World {
    let mut w = World::default();
    w.plots_mut().journal.codex = Codex::with_groups([1, 2, 3]);
    w.plots_mut().journal.codex.add_codex_entry(1, "cod_a", 10);
    w
}

/// ScriptConstants.h's EVENT_TYPE_CODEX_CHANGED (100), in queue order.
fn codex_events(w: &World) -> Vec<(u32, &Queued)> {
    let mut events = w.pending_events();
    events.retain(|(_, q)| q.event.kind == 100);
    events
}

/// `Journal::UpdateCodexEntry` (0x006F42D0): a resref no group holds changes nothing (the loop runs out to
/// 0x006F4610): no Updated, no alert, no event.
#[test]
fn update_codex_entry_of_a_missing_resref_does_nothing() {
    let mut w = world_with_entry();
    let before = w.plots().journal.codex.clone();
    assert_eq!(
        update_codex_entry(&mut Game::bare(&mut w), "cod_none", 0, 5, true, true, true),
        None
    );
    assert_eq!(w.plots().journal.codex, before);
    assert!(w.told::<CodexUpdate>().is_empty());
    assert!(codex_events(&w).is_empty());
}

/// Journal::UpdateCodexEntry (0x006F42D0) checks Locked before setting the description.
/// Only a newly unlocked entry can get a banner, and notify gates both the alert and event.
#[test]
fn codex_alert_depends_on_notify_previous_lock_and_uber() {
    use CodexAlert::{Banner, Entry};
    for (locked, notify, uber, alert) in [
        (true, false, true, None),
        (true, true, true, Some(Banner)),
        (true, true, false, Some(Entry)),
        (false, true, true, Some(Entry)),
        (false, true, false, Some(Entry)),
    ] {
        let mut w = world_with_entry();
        let mut game = Game::bare(&mut w);
        if !locked {
            update_codex_entry(&mut game, "cod_a", 0, 5, false, false, false);
        }
        let update = update_codex_entry(&mut game, "cod_a", 1, 6, true, notify, uber).unwrap();
        let expected = CodexUpdate {
            resref: "cod_a".into(),
            name: 10,
            was_locked: locked,
            alert,
        };
        assert_eq!(update, expected, "notify {notify}, uber {uber}");
        if notify {
            assert_eq!(w.told::<CodexUpdate>(), [expected]);
        } else {
            assert!(w.told::<CodexUpdate>().is_empty());
        }
        assert_eq!(codex_events(&w).len(), usize::from(notify));
    }
}

/// Journal::UpdateCodexEntry (0x006F42D0) sets only the creator. AddEventNow (0x0064A630)
/// addresses the queue entry to the module. The CScriptEvent keeps its 0x0069BAC0 target.
#[test]
fn codex_update_leaves_the_script_event_target_invalid() {
    let mut w = world_with_entry();
    update_codex_entry(&mut Game::bare(&mut w), "cod_a", 0, 5, true, true, false);
    let [(_, q)]: [(_, &Queued); 1] = codex_events(&w).try_into().expect("one event");
    assert_eq!(q.event.target, crate::scripting::value::OBJECT_INVALID);
}

/// `Journal::UpdateCodexEntry` (0x006F42D0): the event's string 0 is the resref (0x006F45AD); int 0 is 1 for an
/// entry locked before and open now, else 0 (0x006F45B2-0x006F45D2); int 1 the name's string id (0x006F45EA); int 2
/// the text's (0x006F45FB).
#[test]
fn update_codex_entry_fills_the_event_with_resref_unlock_name_and_text() {
    let mut w = world_with_entry();
    w.set_clocks(0, 1234, 0.0);
    // AddEventNow (0x0064A630) appends behind other events due in this millisecond.
    for (flag, text) in [(0, 5), (1, 6)] {
        update_codex_entry(&mut Game::bare(&mut w), "cod_a", flag, text, true, true, false);
        assert_eq!(codex_events(&w).len(), flag + 1);
    }
    for ((to, q), ints) in codex_events(&w).into_iter().zip([[1, 10, 5], [0, 10, 6]]) {
        assert_eq!((to, q.event.creator, q.at), (w.module(), w.module(), 1234));
        assert_eq!(q.event.data.ints(), ints);
        assert_eq!(q.event.data.strings(), ["cod_a"]);
    }
}

/// `Journal::UpdateCodexEntry` (0x006F42D0) through `Notifications::AddCodexAlert` (0x00629D00): in the loading
/// mode the plain alert is dropped and the banner (`AddUberCodexAlert` 0x006290E0) is not; the event is queued
/// either way.
#[test]
fn update_codex_entry_loading_drops_the_plain_alert_but_not_the_banner() {
    let loading = || {
        let mut w = world_with_entry();
        w.game_mode_controller_mut()
            .set_mode_for_test(crate::gui::GameMode::Loading);
        w
    };
    let mut w = loading();
    let mut game = Game::bare(&mut w);
    update_codex_entry(&mut game, "cod_a", 0, 5, true, true, false);
    update_codex_entry(&mut game, "cod_a", 1, 6, true, true, false);
    assert!(w.told::<CodexUpdate>().is_empty());
    assert_eq!(codex_events(&w).len(), 2);
    let mut w = loading();
    let u = update_codex_entry(&mut Game::bare(&mut w), "cod_a", 0, 5, true, true, true).unwrap();
    assert_eq!(u.alert, Some(CodexAlert::Banner));
    assert_eq!(w.told::<CodexUpdate>(), [u]);
    assert_eq!(codex_events(&w).len(), 1);
}
