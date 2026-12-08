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

/// The codex-updated events queued, as (to, event).
fn codex_events(w: &World) -> Vec<(u32, &Queued)> {
    let mut events = w.pending_events();
    events.retain(|(_, q)| q.event.kind == CODEX_UPDATED_EVENT);
    events
}

/// `Journal::UpdateCodexEntry` (0x006F42D0): a resref no group holds changes nothing (the loop runs out to
/// 0x006F4610): no Updated, no alert, no event.
#[test]
fn update_codex_entry_of_a_missing_resref_does_nothing() {
    let mut w = world_with_entry();
    let before = w.plots().journal.codex.clone();
    assert_eq!(
        update_codex_entry(&mut Game::new(&mut w, None, None), "cod_none", 0, 5, true, true, true),
        None
    );
    assert_eq!(w.plots().journal.codex, before);
    assert!(codex_events(&w).is_empty());
}

/// `Journal::UpdateCodexEntry` (0x006F42D0): without `notify` (`JZ` at 0x006F4404) no alert is raised and no event
/// queued.
#[test]
fn update_codex_entry_without_notify_raises_nothing() {
    let mut w = world_with_entry();
    let u = update_codex_entry(&mut Game::new(&mut w, None, None), "cod_a", 0, 5, true, false, true).unwrap();
    assert_eq!(u.alert, None);
    assert!(w.told::<CodexUpdate>().is_empty());
    assert!(codex_events(&w).is_empty());
}

/// `Journal::UpdateCodexEntry` (0x006F42D0): an entry open before the call (Locked read at 0x006F439A, before
/// SetDescription) gets the plain alert (`AddCodexAlert(resref, 0)`, 0x006F4510), `uber` or not.
#[test]
fn update_codex_entry_an_open_entry_gets_the_plain_alert() {
    for uber in [false, true] {
        let mut w = world_with_entry();
        let mut game = Game::new(&mut w, None, None);
        update_codex_entry(&mut game, "cod_a", 0, 5, false, false, false);
        let u = update_codex_entry(&mut game, "cod_a", 1, 6, true, true, uber).unwrap();
        assert!(!u.was_locked);
        assert_eq!(u.alert, Some(CodexAlert::Entry));
        assert_eq!(w.told::<CodexUpdate>(), [u]);
    }
}

/// `Journal::UpdateCodexEntry` (0x006F42D0): a locked entry gets the banner (`AddUberCodexAlert`, 0x006F4509) with
/// `uber`, the plain alert without (`JZ` at 0x006F44DC); the update carries the resref and the entry's name for the
/// banner.
#[test]
fn update_codex_entry_a_locked_entry_gets_the_banner_only_with_uber() {
    for (uber, alert) in [(true, CodexAlert::Banner), (false, CodexAlert::Entry)] {
        let mut w = world_with_entry();
        let u = update_codex_entry(&mut Game::new(&mut w, None, None), "cod_a", 0, 5, true, true, uber).unwrap();
        assert!(u.was_locked);
        assert_eq!(u.alert, Some(alert));
        assert_eq!((u.resref.as_str(), u.name), ("cod_a", 10));
    }
}

/// `Journal::UpdateCodexEntry` (0x006F42D0): with `notify` one event [`CODEX_UPDATED_EVENT`] (+0x20 = 100,
/// 0x006F45A3) is queued to the module from the module (+0x24, `AddEventDeltaTime(0, 0, module, module, 10, event)`
/// 0x006F460B), due now.
#[test]
fn update_codex_entry_queues_the_event_to_the_module_now() {
    let mut w = world_with_entry();
    update_codex_entry(&mut Game::new(&mut w, None, None), "cod_a", 0, 5, true, true, false);
    let module = w.module();
    let [(to, q)]: [(u32, &Queued); 1] = codex_events(&w).try_into().expect("one event");
    assert_eq!(to, module);
    assert_eq!((q.event.creator, q.event.target), (module, module));
    assert_eq!(q.at, w.world_ms());
}

/// `Journal::UpdateCodexEntry` (0x006F42D0): the event's string 0 is the resref (0x006F45AD); int 0 is 1 for an
/// entry locked before and open now, else 0 (0x006F45B2-0x006F45D2); int 1 the name's string id (0x006F45EA); int 2
/// the text's (0x006F45FB).
#[test]
fn update_codex_entry_fills_the_event_with_resref_unlock_name_and_text() {
    let mut w = world_with_entry();
    let mut game = Game::new(&mut w, None, None);
    update_codex_entry(&mut game, "cod_a", 0, 5, true, true, false);
    update_codex_entry(&mut game, "cod_a", 1, 6, true, true, false);
    let events = codex_events(&w);
    assert_eq!(events.len(), 2);
    let mut ints = [events[0].1.event.data.ints(), events[1].1.event.data.ints()];
    ints.sort();
    assert_eq!(ints, [&[0, 10, 6], &[1, 10, 5]]);
    assert!(events.iter().all(|(_, q)| q.event.data.strings() == ["cod_a"]));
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
    let mut game = Game::new(&mut w, None, None);
    update_codex_entry(&mut game, "cod_a", 0, 5, true, true, false);
    update_codex_entry(&mut game, "cod_a", 1, 6, true, true, false);
    assert!(w.told::<CodexUpdate>().is_empty());
    assert_eq!(codex_events(&w).len(), 2);
    let mut w = loading();
    let u = update_codex_entry(&mut Game::new(&mut w, None, None), "cod_a", 0, 5, true, true, true).unwrap();
    assert_eq!(w.told::<CodexUpdate>(), [u]);
}
