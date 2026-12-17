use super::backend::{Fs, Shared};
use super::observers::Observers;
use paragon_core::gui::tree::observer::Walk;
use ruffle_core::external::{FsCommandProvider, Value};
use std::rc::Rc;

/// Gui::pump_tokens walks these ids and paths in registration order.
fn watched(observers: &Observers) -> Vec<(i64, &str, f32)> {
    observers
        .list
        .iter()
        .map(|o| (o.id, o.token.path(), o.token.delay()))
        .collect()
}

/// GuiMovie::AddTokenObserver (0x0051A3C0) decrements the movie's initial 0x7FFFFFFF only
/// for new labels. HasTokenObserver (0x00519340) matches case and Rebind (0x00524B80)
/// keeps the original path. The host also accepts calls without a string label.
#[test]
fn legacy_observers_allocate_ids_only_for_new_registrations() {
    let mut observers = Observers::default();
    for (label, path, id) in [
        (Some("cb"), "A.B", 0x7FFF_FFFE),
        (Some("cb"), "A.B", 0x7FFF_FFFE),
        (Some("other"), "C.D", 0x7FFF_FFFD),
        (Some("cb"), "E.F", 0x7FFF_FFFE),
        (Some("CB"), "A.B", 0x7FFF_FFFC),
        (None, "A.B", 0x7FFF_FFFB),
        (None, "A.B", 0x7FFF_FFFA),
    ] {
        assert_eq!(
            observers.legacy(label.map(str::to_owned), path),
            id,
            "{label:?} on {path}"
        );
    }
    assert_eq!(
        watched(&observers),
        [
            (0x7FFF_FFFE, "A.B", 0.0),
            (0x7FFF_FFFD, "C.D", 0.0),
            (0x7FFF_FFFC, "A.B", 0.0),
            (0x7FFF_FFFB, "A.B", 0.0),
            (0x7FFF_FFFA, "A.B", 0.0),
        ]
    );
}

/// AddTokenObserver (0x0051A3C0) and Rebind (0x00524B80) both call Refresh (0x005C7CE0).
/// A repeated label must receive even an unchanged value again, without waiting a frame.
#[test]
fn a_new_or_rebound_observer_delivers_immediately() {
    let mut observers = Observers::default();
    for path in ["A.B", "A.B", "C.D"] {
        observers.legacy(Some("a".into()), path);
        let token = &mut observers.list[0].token;
        assert_eq!(token.path(), "A.B");
        assert!(token.update(Walk::default(), 0.0));
        assert!(!token.update(Walk::default(), 0.0));
    }
}

/// RemoveTokenObserver (0x0051AB70) and RemoveTokenObserverByID (0x0051ABC0) both free
/// the label and id. AddTokenObserverWithID (0x0051A4A0) uses the label "_cb" plus the id.
#[test]
fn removal_by_either_key_frees_both_for_reuse() {
    for (batch, by_id) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut observers = Observers::default();
        let (label, id, next_id) = if batch {
            observers.add(5, "A.B".into(), 2.0);
            ("_cb5", 5, 0x7FFF_FFFE)
        } else {
            let id = observers.legacy(Some("a".into()), "A.B");
            ("a", id, 0x7FFF_FFFD)
        };
        assert!(observers.list[0].token.update(Walk::default(), 0.0));
        if by_id {
            observers.remove_token_observer_by_id(id);
        } else {
            observers.remove_token_observer(label);
        }
        assert!(observers.list.is_empty(), "removing {label} by id = {by_id}");
        assert_eq!(observers.legacy(Some(label.into()), "C.D"), next_id);
        assert_eq!(watched(&observers), [(next_id, "C.D", 0.0)]);
        observers.add(id, "E.F".into(), 3.0);
        assert_eq!(watched(&observers), [(next_id, "C.D", 0.0), (id, "E.F", 3.0)]);
        assert!(observers.list[1].token.update(Walk::default(), 0.0));
        let new_label = if batch { "_cb5" } else { "_cb2147483646" };
        assert_eq!(observers.legacy(Some(new_label.into()), "G.H"), id);
    }
}

/// RemoveTokenObserver (0x0051AB70) and RemoveTokenObserverByID (0x0051ABC0)
/// skip missing keys and preserve the other callbacks in delivery order.
#[test]
fn removal_keeps_unrelated_observers() {
    for by_id in [false, true] {
        let mut observers = Observers::default();
        observers.remove_token_observer("a");
        observers.remove_token_observer_by_id(5);
        assert!(observers.list.is_empty());

        let a = observers.legacy(Some("a".into()), "A.B");
        let b = observers.legacy(Some("b".into()), "C.D");
        let c = observers.legacy(Some("c".into()), "E.F");
        observers.remove_token_observer("absent");
        observers.remove_token_observer("A");
        observers.remove_token_observer_by_id(6);
        assert_eq!(watched(&observers), [(a, "A.B", 0.0), (b, "C.D", 0.0), (c, "E.F", 0.0)]);
        if by_id {
            observers.remove_token_observer_by_id(b);
        } else {
            observers.remove_token_observer("b");
        }
        assert_eq!(watched(&observers), [(a, "A.B", 0.0), (c, "E.F", 0.0)]);
    }
}

/// GuiFSCommand::RemoveTokenObserver (0x0051B570) uses the argument as the label and
/// leaves the last fscommand's return value alone.
#[test]
fn remove_token_observer_is_the_movies_fscommand() {
    let shared = Rc::new(Shared::default());
    shared.observers.borrow_mut().legacy(Some("a".into()), "A.B");
    let b = shared.observers.borrow_mut().legacy(Some("b".into()), "C.D");
    *shared.retval.borrow_mut() = Some(Value::Number(1.0));
    assert!(Fs(shared.clone()).on_fs_command("RemoveTokenObserver", "a"));
    assert_eq!(watched(&shared.observers.borrow()), [(b, "C.D", 0.0)]);
    assert_eq!(*shared.retval.borrow(), Some(Value::Number(1.0)));
}

/// Reset (0x0051A2F0) clears labels and calls DeleteTokenObserversByID (0x00519230).
/// It leaves the legacy id counter alone, even when called again on an empty movie.
#[test]
fn reset_frees_all_observers_but_preserves_the_id_counter() {
    for (populated, next_id) in [(false, 0x7FFF_FFFE), (true, 0x7FFF_FFFC)] {
        let mut observers = Observers::default();
        if populated {
            observers.legacy(Some("a".into()), "A.B");
            observers.legacy(Some("b".into()), "C.D");
            observers.add(5, "E.F".into(), 0.0);
            observers.add(6, "G.H".into(), 2.0);
            for observer in &mut observers.list {
                observer.token.update(Walk::default(), 0.0);
            }
        }
        observers.reset();
        assert!(observers.list.is_empty());
        observers.reset();
        assert!(observers.list.is_empty());
        assert_eq!(observers.legacy(Some("a".into()), "I.J"), next_id);
        observers.add(5, "K.L".into(), 3.0);
        assert_eq!(watched(&observers), [(next_id, "I.J", 0.0), (5, "K.L", 3.0)]);
        assert!(observers.list.iter_mut().all(|o| o.token.update(Walk::default(), 0.0)));
        assert_eq!(observers.legacy(Some("_cb6".into()), "M.N"), next_id - 1);
    }
}

/// Reset (0x0051A2F0), then ProcessRemoveTokenObserverBatch (0x0051AC10) and
/// ProcessAddTokenObserverBatch (0x0051A8B0) treat both old ids as absent.
#[test]
fn batches_after_reset_treat_the_old_ids_as_new() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    observers.add(6, "C.D".into(), 2.0);
    observers.reset();
    assert!(observers.process_remove_token_observer_batch(&[Value::Number(5.0)]));
    assert!(observers.list.is_empty());
    let mut batch = triple(6.0, "E.F", 0.0);
    assert_eq!(observers.process_add_token_observer_batch(&mut batch), Some(vec![6]));
    assert_eq!(watched(&observers), [(6, "E.F", 0.0)]);
    assert!(observers.list[0].token.update(Walk::default(), 0.0));
}

/// ProcessRemoveTokenObserverBatch (0x0051AC10) clears a nonempty batch even if it
/// contains an unknown id. Both kinds of observers can be removed by id.
#[test]
fn removal_batches_report_whether_to_clear_and_skip_unknown_ids() {
    for (ids, clear, remaining) in [
        (&[][..], false, &[5, 6, 7, 8, 0x7FFF_FFFE][..]),
        (&[8, 6], true, &[5, 7, 0x7FFF_FFFE]),
        (&[9, 5], true, &[6, 7, 8, 0x7FFF_FFFE]),
        (&[5], true, &[6, 7, 8, 0x7FFF_FFFE]),
        (&[0x7FFF_FFFE], true, &[5, 6, 7, 8]),
    ] {
        let mut observers = Observers::default();
        for id in [5, 6, 7, 8] {
            observers.add(id, "A.B".into(), 0.0);
        }
        observers.legacy(Some("a".into()), "C.D");
        let batch: Vec<_> = ids.iter().map(|&id| Value::Number(f64::from(id))).collect();
        assert_eq!(observers.process_remove_token_observer_batch(&batch), clear, "{ids:?}");
        let held: Vec<_> = observers.list.iter().map(|o| o.id).collect();
        assert_eq!(held, remaining, "{ids:?}");
    }
}

/// AddTokenObserverWithID (0x0051A4A0) registers each path and delay under a "_cb" label.
/// HasTokenObserver (0x00519340) finds the same entry, even for a different path.
#[test]
fn batch_labels_find_the_registered_observer() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    observers.add(6, "C.D".into(), 2.0);
    assert_eq!(watched(&observers), [(5, "A.B", 0.0), (6, "C.D", 2.0)]);
    for (label, id) in [("_cb5", 5), ("_cb6", 6)] {
        assert_eq!(observers.legacy(Some(label.into()), "E.F"), id);
    }
    assert_eq!(watched(&observers), [(5, "A.B", 0.0), (6, "C.D", 2.0)]);
    observers.remove_token_observer("_cb5");
    assert_eq!(watched(&observers), [(6, "C.D", 2.0)]);
    for (id, label) in [(42, "_cb42"), (0x7FFF_FFFE, "_cb2147483646")] {
        observers.add(id, "G.H".into(), 0.0);
        assert_eq!(observers.legacy(Some(label.into()), "I.J"), id);
    }
}

/// AddTokenObserverWithID (0x0051A4A0) overwrites a matching legacy label but leaves
/// the former observer registered by its own id.
#[test]
fn batch_registration_takes_over_a_matching_legacy_label() {
    let mut observers = Observers::default();
    let old = observers.legacy(Some("_cb5".into()), "A.B");
    observers.add(5, "C.D".into(), 0.0);
    assert_eq!(observers.legacy(Some("_cb5".into()), "E.F"), 5);
    assert_eq!(watched(&observers), [(old, "A.B", 0.0), (5, "C.D", 0.0)]);
    observers.remove_token_observer("_cb5");
    assert_eq!(watched(&observers), [(old, "A.B", 0.0)]);
}

/// AddTokenObserver (0x0051A3C0) writes only its own label, never an implicit "_cb" label.
#[test]
fn a_legacy_id_does_not_take_over_a_matching_batch_label() {
    let mut observers = Observers::default();
    let first = observers.legacy(Some("_cb2147483645".into()), "A.B");
    assert_eq!(observers.legacy(Some("x".into()), "C.D"), 0x7FFF_FFFD);
    assert_eq!(observers.legacy(Some("_cb2147483645".into()), "E.F"), first);
    assert_eq!(watched(&observers), [(first, "A.B", 0.0), (0x7FFF_FFFD, "C.D", 0.0)]);
}

/// AddTokenObserverWithID (0x0051A4A0) refreshes new and existing ids immediately.
/// On a hit (0x005191E0) only the path changes. Delay and elapsed time survive.
#[test]
fn updating_an_id_refreshes_the_path_and_preserves_its_wait() {
    for (path, delay) in [("A.B", 2.0), ("C.D", 0.0), ("C.D", 7.0)] {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 2.0);
        let changed = Walk {
            trail: 1,
            text: Some("x".into()),
        };
        let token = &mut observers.list[0].token;
        assert!(token.update(Walk::default(), 0.0));
        assert!(!token.update(changed.clone(), 1.0));
        observers.add(5, path.into(), delay);
        assert_eq!(watched(&observers), [(5, path, 2.0)]);
        let token = &mut observers.list[0].token;
        assert!(token.update(Walk::default(), 0.0));
        assert!(token.update(changed, 1.0), "one second already elapsed");
        assert_eq!(observers.legacy(Some("_cb5".into()), "E.F"), 5);
    }
}

fn triple(id: f64, path: &str, delay: f64) -> [Value; 3] {
    [Value::Number(id), Value::String(path.into()), Value::Number(delay)]
}

/// ProcessAddTokenObserverBatch (0x0051A8B0) reads only whole triples and clears
/// the movie's array only once there is at least one whole triple.
#[test]
fn partial_triples_never_create_observers() {
    for len in 0..=5 {
        let mut batch = [triple(5.0, "A.B", 0.0), triple(6.0, "C.D", 0.0)].concat();
        let mut observers = Observers::default();
        let added = observers.process_add_token_observer_batch(&mut batch[..len]);
        if len < 3 {
            assert_eq!(added, None);
            assert!(observers.list.is_empty());
        } else {
            assert_eq!(added, Some(vec![5]));
            assert_eq!(watched(&observers), [(5, "A.B", 0.0)]);
        }
    }
}

/// ProcessAddTokenObserverBatch (0x0051A8B0) truncates ids toward zero, narrows the
/// delay to a float and registers paths in movie order.
#[test]
fn addition_batches_preserve_order_and_convert_the_id_and_delay() {
    let mut observers = Observers::default();
    let mut batch = [triple(7.0, "A.B", 0.0), triple(5.7, "C.D", 0.1)].concat();
    assert_eq!(observers.process_add_token_observer_batch(&mut batch), Some(vec![7, 5]));
    assert_eq!(watched(&observers), [(7, "A.B", 0.0), (5, "C.D", 0.1_f32)]);
}

/// ProcessAddTokenObserverBatch (0x0051A8B0) skips non-string paths and still
/// empties the batch if every triple was skipped.
#[test]
fn addition_batches_skip_invalid_paths_and_still_clear() {
    for invalid in [Value::Number(1.0), Value::Undefined] {
        let mut observers = Observers::default();
        let mut batch = [Value::Number(5.0), invalid, Value::Number(0.0)];
        assert_eq!(observers.process_add_token_observer_batch(&mut batch), Some(vec![]));
        assert!(observers.list.is_empty());
        let mut mixed = [batch, triple(6.0, "C.D", 0.0)].concat();
        assert_eq!(observers.process_add_token_observer_batch(&mut mixed), Some(vec![6]));
        assert_eq!(watched(&observers), [(6, "C.D", 0.0)]);
    }
}

/// ProcessAddTokenObserverBatch (0x0051A8B0) preserves an existing id's delay.
/// After a removal (0x0051AC10), HasTokenObserverWithID (0x005191E0) must miss.
#[test]
fn addition_batches_retarget_existing_ids_but_replace_removed_ids() {
    for (remove, delay, expected) in [(false, 7.0, 2.0), (true, 3.0, 3.0)] {
        let mut observers = Observers::default();
        let mut first = triple(5.0, "A.B", 2.0);
        let mut second = triple(5.0, "C.D", delay);
        assert_eq!(observers.process_add_token_observer_batch(&mut first), Some(vec![5]));
        if remove {
            assert!(observers.process_remove_token_observer_batch(&[Value::Number(5.0)]));
        }
        assert_eq!(observers.process_add_token_observer_batch(&mut second), Some(vec![5]));
        assert_eq!(watched(&observers), [(5, "C.D", expected)]);
    }
}

/// GuiFSCommand::AddTokenObserver 0x0051B3E0 parses label, extra and path, then
/// returns the id allocated by GuiMovie::AddTokenObserver 0x0051A3C0.
#[test]
fn proof_bridge_fscommand_add_returns_the_legacy_id() {
    let shared = Rc::new(Shared::default());
    Fs(shared.clone()).on_fs_command("AddTokenObserver", "area callback Area.Name");
    let observers = shared.observers.borrow();
    let entry = observers.list.first().map(|o| (o.label.as_deref(), o.token.path()));
    assert_eq!(
        (shared.retval.borrow().clone(), entry),
        (Some(Value::Number(2147483646.0)), Some((Some("area"), "Area.Name")))
    );
}

/// GuiFSCommand::RemoveTokenObserverByID 0x005207A0 reads the id and calls
/// GuiMovie::RemoveTokenObserverByID 0x0051ABC0 on the same map as batch removal.
#[test]
fn proof_bridge_fscommand_remove_by_id_releases_the_observer() {
    let shared = Rc::new(Shared::default());
    shared.observers.borrow_mut().add(8, "Area.Name".into(), 0.0);
    Fs(shared.clone()).on_fs_command("RemoveTokenObserverByID", "8");
    assert_eq!(shared.observers.borrow().list.len(), 0);
}

/// GuiMovie::RemoveTokenObserverByID 0x0051ABC0 erases the original label even if
/// AddTokenObserverWithID 0x0051A4A0 has since mapped it to another id.
#[test]
fn proof_bridge_removing_shadowed_id_erases_the_reused_label() {
    let mut observers = Observers::default();
    let old = observers.legacy(Some("_cb8".into()), "Area.Name");
    observers.add(8, "Party.SelectedCount".into(), 0.0);
    observers.remove_token_observer_by_id(old);
    observers.remove_token_observer("_cb8");
    assert_eq!(observers.list.first().map(|o| o.id), Some(8));
}
