use super::backend::{Fs, Shared};
use super::observers::{Observer, Observers};
use paragon_core::gui::tokens;
use paragon_core::gui::tree::observer::Walk;
use ruffle_core::external::{FsCommandProvider, Value};
use std::rc::Rc;

#[test]
fn a_label_held_gives_its_first_observer_back() {
    let mut observers = Observers::default();
    let a = observers.legacy(Some("cb".into()), "A.B");
    assert_eq!(a, 0x7FFF_FFFE);
    let b = observers.legacy(Some("other".into()), "C.D");
    assert_eq!(b, 0x7FFF_FFFD);
    // The same label: the same id, the first path kept, the list not grown.
    assert_eq!(observers.legacy(Some("cb".into()), "E.F"), a);
    assert_eq!(observers.list.len(), 2);
    assert_eq!(observers.list[0].token.path(), "A.B");
    // No label: always a new one.
    assert_ne!(observers.legacy(None, "A.B"), observers.legacy(None, "A.B"));
}

/// `GuiMovie::AddTokenObserver` 0x0051A3C0: a new label's id is the movie's count (+0x98, 0x7FFFFFFF from
/// `GuiMovie::GuiMovie` 0x0051A109) taken down by one first (0x0051A414), so 0x7FFFFFFE and then 0x7FFFFFFD.
#[test]
fn add_token_observer_0x0051a3c0_counts_ids_down_from_0x7fffffff() {
    let mut observers = Observers::default();
    assert_eq!(observers.legacy(Some("a".into()), "A.B"), 0x7FFF_FFFE);
    assert_eq!(observers.legacy(Some("b".into()), "A.B"), 0x7FFF_FFFD);
    assert_eq!(observers.legacy(Some("c".into()), "A.B"), 0x7FFF_FFFC);
}

/// `GuiMovie::AddTokenObserver` 0x0051A3C0: a new observer watches the given path, its delay 0.0 (0x0051A440).
#[test]
fn add_token_observer_0x0051a3c0_watches_the_path_without_delay() {
    let mut observers = Observers::default();
    let id = observers.legacy(Some("a".into()), "A.B");
    let o = observers.list.iter().find(|o| o.id == id).unwrap();
    assert_eq!(o.token.path(), "A.B");
    assert_eq!(o.token.delay(), 0.0);
}

/// `GuiMovie::AddTokenObserver` 0x0051A3C0: a new observer is refreshed at once (0x0051A483): nothing has been told
/// yet, so its first value is due in the round that follows, with no time passed.
#[test]
fn add_token_observer_0x0051a3c0_resolves_a_new_observer_at_once() {
    let mut observers = Observers::default();
    observers.legacy(Some("a".into()), "A.B");
    assert!(observers.list[0].token.is_unread());
}

/// `GuiMovie::AddTokenObserver` 0x0051A3C0: a new observer is put under its label (0x0051A468), so the same label
/// again finds it.
#[test]
fn add_token_observer_0x0051a3c0_holds_a_new_observer_under_its_label() {
    let mut observers = Observers::default();
    let id = observers.legacy(Some("a".into()), "A.B");
    assert_eq!(observers.list[0].label.as_deref(), Some("a"));
    assert_eq!(observers.legacy(Some("a".into()), "A.B"), id);
}

/// `GuiMovie::AddTokenObserver` 0x0051A3C0: a label held returns its observer's id (+0x9C, 0x0051A404), makes none
/// and leaves the count alone: the next new label still gets the next id.
#[test]
fn add_token_observer_0x0051a3c0_uses_no_id_for_a_label_held() {
    let mut observers = Observers::default();
    let a = observers.legacy(Some("a".into()), "A.B");
    assert_eq!(observers.legacy(Some("a".into()), "A.B"), a);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.legacy(Some("b".into()), "A.B"), a - 1);
}

/// `GuiMovie::AddTokenObserver` 0x0051A3C0: a label held keeps its first path; only the callback is rebound
/// (`ScaleformTokenObserver::Rebind` 0x00524B80 writes +0x64, not the path).
#[test]
fn add_token_observer_0x0051a3c0_keeps_a_held_labels_first_path() {
    let mut observers = Observers::default();
    observers.legacy(Some("a".into()), "A.B");
    observers.legacy(Some("a".into()), "C.D");
    assert_eq!(observers.list[0].token.path(), "A.B");
}

/// `GuiMovie::AddTokenObserver` 0x0051A3C0: a label held is refreshed again (`Rebind` 0x00524B80 calls `Refresh`
/// 0x005C7CE0), so the value told before is told again though it has not changed.
#[test]
fn add_token_observer_0x0051a3c0_resolves_a_held_label_again() {
    let mut observers = Observers::default();
    observers.legacy(Some("a".into()), "A.B");
    tell(&mut observers.list[0], "x");
    observers.legacy(Some("a".into()), "A.B");
    assert!(observers.list[0].token.is_unread());
}

/// `GuiMovie::RemoveTokenObserver` 0x0051AB70: the observer under the label is dropped, so no round tells it
/// anything.
#[test]
fn remove_token_observer_0x0051ab70_drops_the_observer_under_the_label() {
    let mut observers = Observers::default();
    let id = observers.legacy(Some("a".into()), "A.B");
    observers.remove_token_observer("a");
    assert!(observers.list.iter().all(|o| o.id != id));
    assert!(observers.list.is_empty());
}

/// `GuiMovie::RemoveTokenObserver` 0x0051AB70: its id is erased too (the id map +0x84, 0x0051ABA0): an observer
/// added later under that id is a new one, with the new path and nothing told yet.
#[test]
fn remove_token_observer_0x0051ab70_frees_the_id() {
    let mut observers = Observers::default();
    let id = observers.legacy(Some("a".into()), "A.B");
    tell(&mut observers.list[0], "x");
    observers.remove_token_observer("a");
    observers.add(id, "C.D".into(), 0.0);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].token.path(), "C.D");
    assert!(observers.list[0].token.is_unread());
    assert_eq!(observers.list[0].label, Some(tokens::batch_label(id)));
}

/// `GuiMovie::RemoveTokenObserver` 0x0051AB70: its label is erased (0x0051ABA8): `AddTokenObserver` with it makes a
/// new observer, with the next id and the new path.
#[test]
fn remove_token_observer_0x0051ab70_frees_the_label() {
    let mut observers = Observers::default();
    let a = observers.legacy(Some("a".into()), "A.B");
    observers.remove_token_observer("a");
    let b = observers.legacy(Some("a".into()), "C.D");
    assert_eq!(b, a - 1);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].token.path(), "C.D");
}

/// `GuiMovie::RemoveTokenObserver` 0x0051AB70: a label not held (`FindOrDefault` 0x00680000 gives the null default,
/// 0x0051AB89) does nothing.
#[test]
fn remove_token_observer_0x0051ab70_does_nothing_for_a_label_not_held() {
    let mut observers = Observers::default();
    observers.remove_token_observer("a");
    assert!(observers.list.is_empty());
    let id = observers.legacy(Some("a".into()), "A.B");
    observers.remove_token_observer("b");
    observers.remove_token_observer("A");
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].id, id);
}

/// `GuiMovie::RemoveTokenObserver` 0x0051AB70: only the observer under the label goes; the others keep their
/// places.
#[test]
fn remove_token_observer_0x0051ab70_keeps_the_others() {
    let mut observers = Observers::default();
    let a = observers.legacy(Some("a".into()), "A.B");
    let b = observers.legacy(Some("b".into()), "C.D");
    let c = observers.legacy(Some("c".into()), "E.F");
    observers.remove_token_observer("b");
    let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
    assert_eq!(ids, [a, c]);
    assert_ne!(a, b);
}

/// `GuiMovie::RemoveTokenObserver` 0x0051AB70 looks in the label map `AddTokenObserverWithID` 0x0051A4A0 puts a
/// batch observer in under "_cb" and its id (0x0051A550): that label removes it.
#[test]
fn remove_token_observer_0x0051ab70_removes_a_batch_observer_by_its_label() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    observers.add(6, "C.D".into(), 0.0);
    observers.remove_token_observer(&tokens::batch_label(5));
    let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
    assert_eq!(ids, [6]);
}

/// `GuiFSCommand::RemoveTokenObserver` 0x0051B570: the movie's fscommand passes its argument as the label
/// (0x0051B59C) and sets no `fsc_retval`.
#[test]
fn remove_token_observer_0x0051ab70_is_the_movies_fscommand() {
    let shared = Rc::new(Shared::default());
    let id = shared.observers.borrow_mut().legacy(Some("a".into()), "A.B");
    shared.observers.borrow_mut().legacy(Some("b".into()), "C.D");
    *shared.retval.borrow_mut() = Some(Value::Number(1.0));
    assert!(Fs(shared.clone()).on_fs_command("RemoveTokenObserver", "a"));
    assert!(shared.observers.borrow().list.iter().all(|o| o.id != id));
    assert_eq!(shared.observers.borrow().list.len(), 1);
    assert_eq!(*shared.retval.borrow(), Some(Value::Number(1.0)));
}

/// `GuiMovie::DeleteTokenObserversByID` 0x00519230: every observer the id map holds is deleted (0x0051927D), a
/// batch's and `AddTokenObserver`'s alike, so no id is held after.
#[test]
fn delete_token_observers_by_id_0x00519230_deletes_every_observer() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    observers.add(6, "C.D".into(), 2.0);
    let legacy = observers.legacy(Some("a".into()), "E.F");
    observers.delete_token_observers_by_id();
    assert!(observers.list.is_empty());
    for id in [5, 6, legacy] {
        assert!(observers.list.iter().all(|o| o.id != id));
    }
}

/// `GuiMovie::DeleteTokenObserversByID` 0x00519230: the map is left as a new one is (size 0 at 0x005192A9, its head
/// linked to itself at 0x005192A3 to 0x005192B6), so an id held before is added again as a new observer, with the
/// new path and nothing told yet.
#[test]
fn delete_token_observers_by_id_0x00519230_leaves_a_map_that_takes_the_ids_again() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    tell(&mut observers.list[0], "x");
    observers.delete_token_observers_by_id();
    observers.add(5, "C.D".into(), 0.0);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].id, 5);
    assert_eq!(observers.list[0].token.path(), "C.D");
    assert!(observers.list[0].token.is_unread());
}

/// `GuiMovie::DeleteTokenObserversByID` 0x00519230: a map holding nothing is left holding nothing (the loop ends at
/// once, 0x0051925A), and takes an observer after as before.
#[test]
fn delete_token_observers_by_id_0x00519230_leaves_an_empty_map_empty() {
    let mut observers = Observers::default();
    observers.delete_token_observers_by_id();
    assert!(observers.list.is_empty());
    observers.delete_token_observers_by_id();
    assert!(observers.list.is_empty());
    observers.add(5, "A.B".into(), 0.0);
    assert_eq!(observers.list.len(), 1);
}

/// `GuiMovie::DeleteTokenObserversByID` 0x00519230: only the id map is its own; the count `AddTokenObserver` gives
/// its ids from is not in it, so the next such observer takes the next id down, not 0x7FFFFFFE again.
#[test]
fn delete_token_observers_by_id_0x00519230_leaves_the_count_of_add_token_observer_ids() {
    let mut observers = Observers::default();
    let a = observers.legacy(Some("a".into()), "A.B");
    let b = observers.legacy(Some("b".into()), "C.D");
    observers.delete_token_observers_by_id();
    assert_eq!(observers.legacy(Some("a".into()), "E.F"), b - 1);
    assert_eq!(a, 0x7FFF_FFFE);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].token.path(), "E.F");
}

/// `GuiMovie::DeleteTokenObserversByID` 0x00519230, then `ProcessRemoveTokenObserverBatch` 0x0051AC10 and
/// `ProcessAddTokenObserverBatch` 0x0051A8B0: a removal of an id deleted finds nothing, and a batch's triple under
/// that id adds it anew.
#[test]
fn delete_token_observers_by_id_0x00519230_then_the_batches_find_no_id_held() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    observers.add(6, "C.D".into(), 0.0);
    observers.delete_token_observers_by_id();
    assert!(observers.process_remove_token_observer_batch(&[Value::Number(5.0)]));
    assert!(observers.list.is_empty());
    let mut batch = [Value::Number(6.0), Value::String("E.F".into()), Value::Number(0.0)];
    assert_eq!(observers.process_add_token_observer_batch(&mut batch), Some(vec![6]));
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].token.path(), "E.F");
    assert!(observers.list[0].token.is_unread());
}

/// `GuiMovie::Reset` 0x0051A2F0: the label map is emptied (0x0051A35C, 0x0051A376), so a label held before is found
/// no more: `AddTokenObserver` under it makes a new observer with the new path (a label held would keep its first
/// path and id), and a batch observer's "_cb" label is gone too.
#[test]
fn reset_0x0051a2f0_leaves_no_label_held() {
    let mut observers = Observers::default();
    let a = observers.legacy(Some("a".into()), "A.B");
    observers.add(5, "C.D".into(), 0.0);
    observers.reset();
    assert!(observers.list.iter().all(|o| o.label.is_none()));
    let again = observers.legacy(Some("a".into()), "E.F");
    assert_ne!(again, a);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].token.path(), "E.F");
    assert!(observers.list[0].token.is_unread());
    observers.remove_token_observer(&tokens::batch_label(5));
    assert_eq!(observers.list.len(), 1);
}

/// `GuiMovie::Reset` 0x0051A2F0: every observer is deleted and the id map emptied (`DeleteTokenObserversByID`
/// 0x00519230, 0x0051A38C), a batch's and `AddTokenObserver`'s alike, so an id held before is added again as a new
/// observer, with the new path and delay and nothing told yet.
#[test]
fn reset_0x0051a2f0_leaves_no_id_held() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    observers.add(6, "C.D".into(), 2.0);
    tell(&mut observers.list[0], "x");
    let legacy = observers.legacy(Some("a".into()), "E.F");
    observers.reset();
    for id in [5, 6, legacy] {
        assert!(observers.list.iter().all(|o| o.id != id));
    }
    assert!(observers.list.is_empty());
    observers.add(5, "G.H".into(), 3.0);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].id, 5);
    assert_eq!(observers.list[0].token.path(), "G.H");
    assert_eq!(observers.list[0].token.delay(), 3.0);
    assert!(observers.list[0].token.is_unread());
}

/// `GuiMovie::Reset` 0x0051A2F0: the count `AddTokenObserver` gives its ids from (+0x98, 0x0051A414) is not written
/// (the writes are to +0x38, +0x5C and +0x60), so the next such observer takes the next id down, not 0x7FFFFFFE
/// again.
#[test]
fn reset_0x0051a2f0_leaves_the_count_of_add_token_observer_ids() {
    let mut observers = Observers::default();
    let a = observers.legacy(Some("a".into()), "A.B");
    let b = observers.legacy(Some("b".into()), "C.D");
    observers.reset();
    assert_eq!(a, 0x7FFF_FFFE);
    assert_eq!(b, 0x7FFF_FFFD);
    assert_eq!(observers.legacy(Some("c".into()), "E.F"), 0x7FFF_FFFC);
}

/// `GuiMovie::Reset` 0x0051A2F0: a movie holding no observers is left holding none (the list clear at 0x0051A35C
/// and the delete loop of 0x0051A38C have nothing to do), twice over, and takes observers after as before.
#[test]
fn reset_0x0051a2f0_leaves_an_empty_movie_empty() {
    let mut observers = Observers::default();
    observers.reset();
    assert!(observers.list.is_empty());
    observers.reset();
    assert!(observers.list.is_empty());
    observers.add(5, "A.B".into(), 0.0);
    assert_eq!(observers.legacy(Some("a".into()), "C.D"), 0x7FFF_FFFE);
    assert_eq!(observers.list.len(), 2);
}

/// `GuiMovie::Reset` 0x0051A2F0, then `ProcessRemoveTokenObserverBatch` 0x0051AC10 and
/// `ProcessAddTokenObserverBatch` 0x0051A8B0: a removal of an id reset away finds nothing, and a batch's triple
/// under that id adds it anew.
#[test]
fn reset_0x0051a2f0_then_the_batches_find_nothing_held() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    observers.add(6, "C.D".into(), 0.0);
    observers.reset();
    assert!(observers.process_remove_token_observer_batch(&[Value::Number(5.0)]));
    assert!(observers.list.is_empty());
    let mut batch = [Value::Number(6.0), Value::String("E.F".into()), Value::Number(0.0)];
    assert_eq!(observers.process_add_token_observer_batch(&mut batch), Some(vec![6]));
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].token.path(), "E.F");
    assert!(observers.list[0].token.is_unread());
}

/// `GuiMovie::RemoveTokenObserverByID` 0x0051ABC0: the observer under the id is dropped from the id map
/// (0x0051ABF3), so an observer added later under that id is a new one, with the new path and nothing told yet.
#[test]
fn remove_token_observer_by_id_0x0051abc0_drops_the_observer_and_frees_its_id() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    tell(&mut observers.list[0], "x");
    observers.remove_token_observer_by_id(5);
    assert!(observers.list.is_empty());
    observers.add(5, "C.D".into(), 0.0);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].token.path(), "C.D");
    assert!(observers.list[0].token.is_unread());
}

/// `GuiMovie::RemoveTokenObserverByID` 0x0051ABC0: the observer's label is erased too (the label map +0x3C,
/// 0x0051ABE7): `AddTokenObserver` with that label makes a new observer, with the next id and the new path.
#[test]
fn remove_token_observer_by_id_0x0051abc0_frees_the_label() {
    let mut observers = Observers::default();
    let a = observers.legacy(Some("a".into()), "A.B");
    observers.remove_token_observer_by_id(a);
    let b = observers.legacy(Some("a".into()), "C.D");
    assert_eq!(b, a - 1);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].token.path(), "C.D");
}

/// `GuiMovie::RemoveTokenObserverByID` 0x0051ABC0: only the observer under the id goes; the others keep their
/// places.
#[test]
fn remove_token_observer_by_id_0x0051abc0_keeps_the_others() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    observers.add(6, "C.D".into(), 0.0);
    observers.add(7, "E.F".into(), 0.0);
    observers.remove_token_observer_by_id(6);
    let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
    assert_eq!(ids, [5, 7]);
}

/// `GuiMovie::RemoveTokenObserverByID` 0x0051ABC0: an id not held (the map's value null, 0x0051ABDB) does nothing.
#[test]
fn remove_token_observer_by_id_0x0051abc0_does_nothing_for_an_id_not_held() {
    let mut observers = Observers::default();
    observers.remove_token_observer_by_id(5);
    assert!(observers.list.is_empty());
    observers.add(5, "A.B".into(), 0.0);
    observers.remove_token_observer_by_id(6);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].id, 5);
}

/// `GuiMovie::RemoveTokenObserverByID` 0x0051ABC0 erases the label `AddTokenObserverWithID` 0x0051A4A0 gave a batch
/// observer (its id and "_cb", 0x0051ABE7): `AddTokenObserver` with that label afterwards finds nothing held and
/// makes a new observer under its own id.
#[test]
fn remove_token_observer_by_id_0x0051abc0_frees_a_batch_observers_label() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    observers.remove_token_observer_by_id(5);
    let id = observers.legacy(Some(tokens::batch_label(5)), "C.D");
    assert_ne!(id, 5);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].id, id);
    assert_eq!(observers.list[0].token.path(), "C.D");
}

/// `GuiMovie::ProcessRemoveTokenObserverBatch` 0x0051AC10: every id of the batch has its observer removed
/// (0x0051AD3B); the observers whose ids are not in it stay, in their places.
#[test]
fn process_remove_token_observer_batch_0x0051ac10_removes_each_id() {
    let mut observers = Observers::default();
    for id in [5, 6, 7, 8] {
        observers.add(id, "A.B".into(), 0.0);
    }
    observers.process_remove_token_observer_batch(&[Value::Number(8.0), Value::Number(6.0)]);
    let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
    assert_eq!(ids, [5, 7]);
}

/// `GuiMovie::ProcessRemoveTokenObserverBatch` 0x0051AC10: an id no observer holds is passed over
/// (`RemoveTokenObserverByID` 0x0051ABC0 does nothing for it) and the ids after it are still removed.
#[test]
fn process_remove_token_observer_batch_0x0051ac10_passes_over_an_id_not_held() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    observers.add(6, "C.D".into(), 0.0);
    let batch = [Value::Number(9.0), Value::Number(5.0)];
    assert!(observers.process_remove_token_observer_batch(&batch));
    let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
    assert_eq!(ids, [6]);
}

/// `GuiMovie::ProcessRemoveTokenObserverBatch` 0x0051AC10: a batch with ids is emptied after (its size set to 0,
/// 0x0051AD6B), so the caller is told to empty it.
#[test]
fn process_remove_token_observer_batch_0x0051ac10_empties_a_batch_with_ids() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    assert!(observers.process_remove_token_observer_batch(&[Value::Number(5.0)]));
}

/// `GuiMovie::ProcessRemoveTokenObserverBatch` 0x0051AC10: an empty batch (size 0, 0x0051AC79) does nothing: no
/// observer is removed and the variable is not written.
#[test]
fn process_remove_token_observer_batch_0x0051ac10_leaves_an_empty_batch() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    assert!(!observers.process_remove_token_observer_batch(&[]));
    assert_eq!(observers.list.len(), 1);
}

/// `GuiMovie::ProcessRemoveTokenObserverBatch` 0x0051AC10 removes by id, the batch's own ids
/// (`AddTokenObserverWithID` 0x0051A4A0): an `AddTokenObserver` observer is removed by the id that call gave back.
#[test]
fn process_remove_token_observer_batch_0x0051ac10_removes_a_labelled_observer_by_its_id() {
    let mut observers = Observers::default();
    let a = observers.legacy(Some("a".into()), "A.B");
    observers.add(5, "C.D".into(), 0.0);
    observers.process_remove_token_observer_batch(&[Value::Number(a as f64)]);
    let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
    assert_eq!(ids, [5]);
}

/// `GuiMovie::HasTokenObserver` 0x00519340: with no observers held (the map's size 0, 0x00519346) no label is held,
/// so `AddTokenObserver` makes a new observer.
#[test]
fn has_token_observer_0x00519340_holds_no_label_when_empty() {
    let mut observers = Observers::default();
    assert_eq!(observers.legacy(Some("cb".into()), "A.B"), 0x7FFF_FFFE);
    assert_eq!(observers.list.len(), 1);
}

/// `GuiMovie::HasTokenObserver` 0x00519340: a label an observer was added under is held, so `AddTokenObserver`
/// gives that observer's id back and makes none.
#[test]
fn has_token_observer_0x00519340_holds_a_label_added() {
    let mut observers = Observers::default();
    let a = observers.legacy(Some("cb".into()), "A.B");
    assert_eq!(observers.legacy(Some("cb".into()), "C.D"), a);
    assert_eq!(observers.list.len(), 1);
}

/// `GuiMovie::HasTokenObserver` 0x00519340: a label nobody was added under is not held, though others are.
#[test]
fn has_token_observer_0x00519340_holds_no_other_label() {
    let mut observers = Observers::default();
    let a = observers.legacy(Some("cb".into()), "A.B");
    let b = observers.legacy(Some("other".into()), "A.B");
    assert_ne!(a, b);
    assert_eq!(observers.list.len(), 2);
}

/// `GuiMovie::HasTokenObserver` 0x00519340: the map's key is a wstring matched exactly, so a label differing only
/// in letter case is not held.
#[test]
fn has_token_observer_0x00519340_matches_case_sensitively() {
    let mut observers = Observers::default();
    let a = observers.legacy(Some("cb".into()), "A.B");
    let b = observers.legacy(Some("CB".into()), "A.B");
    assert_ne!(a, b);
    assert_eq!(observers.list.len(), 2);
}

/// `GuiMovie::HasTokenObserver` 0x00519340 looks in the one map `AddTokenObserverWithID` 0x0051A4A0 registers its
/// observers in, under "_cb" and the id (0x0051A550): that label is held, and `AddTokenObserver` gives the id back.
#[test]
fn has_token_observer_0x00519340_holds_a_batch_observers_label() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    assert_eq!(observers.legacy(Some(tokens::batch_label(5)), "C.D"), 5);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].token.path(), "A.B");
}

/// `GuiMovie::HasTokenObserverWithID` 0x005191E0: an id registered is held (find is not the map's end, 0x00519216),
/// so `AddTokenObserverWithID` 0x0051A4A0 updates that observer (its new path, its delay kept, told again) and adds
/// none.
#[test]
fn has_token_observer_with_id_0x005191e0_holds_an_id_added() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 2.0);
    tell(&mut observers.list[0], "x");
    observers.add(5, "C.D".into(), 0.0);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].id, 5);
    assert_eq!(observers.list[0].token.path(), "C.D");
    assert_eq!(observers.list[0].token.delay(), 2.0);
    assert!(observers.list[0].token.is_unread());
}

/// `GuiMovie::HasTokenObserverWithID` 0x005191E0: an id never registered is not held (find is the map's end), so
/// `AddTokenObserverWithID` 0x0051A4A0 registers a new observer under it, with its path and delay, under "_cb" and
/// the id.
#[test]
fn has_token_observer_with_id_0x005191e0_holds_no_id_when_empty() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 2.0);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].id, 5);
    assert_eq!(observers.list[0].token.path(), "A.B");
    assert_eq!(observers.list[0].token.delay(), 2.0);
    assert_eq!(observers.list[0].label, Some(tokens::batch_label(5)));
}

/// `GuiMovie::HasTokenObserverWithID` 0x005191E0: an id whose observer was removed (`RemoveTokenObserverByID`
/// 0x0051ABC0, from `ProcessRemoveTokenObserverBatch` 0x0051AC10) is no longer held, so adding it again makes a new
/// observer with the new delay.
#[test]
fn has_token_observer_with_id_0x005191e0_holds_no_id_removed() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 2.0);
    observers.process_remove_token_observer_batch(&[Value::Number(5.0)]);
    observers.add(5, "C.D".into(), 3.0);
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].token.path(), "C.D");
    assert_eq!(observers.list[0].token.delay(), 3.0);
}

/// `GuiMovie::HasTokenObserverWithID` 0x005191E0: the map's key is the id matched exactly (find 0x007F4F60), so
/// another id held does not make this one held: both observers stay, each with its own path.
#[test]
fn has_token_observer_with_id_0x005191e0_holds_no_other_id() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    observers.add(6, "C.D".into(), 0.0);
    let held: Vec<(i64, &str)> = observers.list.iter().map(|o| (o.id, o.token.path())).collect();
    assert_eq!(held, [(5, "A.B"), (6, "C.D")]);
}

/// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: an id not held gets a new observer of the path with the given
/// delay (0x0051A538), held under the id (0x0051A569) after the observers already there.
#[test]
fn add_token_observer_with_id_0x0051a4a0_makes_a_new_observer_for_a_new_id() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    observers.add(6, "C.D".into(), 2.0);
    let held: Vec<(i64, &str, f32)> = observers
        .list
        .iter()
        .map(|o| (o.id, o.token.path(), o.token.delay()))
        .collect();
    assert_eq!(held, [(5, "A.B", 0.0), (6, "C.D", 2.0)]);
}

/// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: a new observer is put in the label map under "_cb" and the id
/// (0x0051A550), so `RemoveTokenObserver` 0x0051AB70 finds it by that label.
#[test]
fn add_token_observer_with_id_0x0051a4a0_labels_a_new_observer_cb_and_its_id() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 0.0);
    assert_eq!(observers.list[0].label, Some(tokens::batch_label(5)));
    observers.remove_token_observer(&tokens::batch_label(5));
    assert!(observers.list.is_empty());
}

/// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: the label map's `operator[]` (0x0051A550) overwrites the entry,
/// so an `AddTokenObserver` observer under the same "_cb" label is no longer found by it: `HasTokenObserver`
/// 0x00519340 and `RemoveTokenObserver` 0x0051AB70 find the new one, and the old stays held under its own id.
#[test]
fn add_token_observer_with_id_0x0051a4a0_takes_the_label_over() {
    let mut observers = Observers::default();
    let old = observers.legacy(Some(tokens::batch_label(5)), "A.B");
    assert_ne!(old, 5);
    observers.add(5, "C.D".into(), 0.0);
    assert_eq!(observers.legacy(Some(tokens::batch_label(5)), "E.F"), 5);
    assert_eq!(observers.list.len(), 2);
    observers.remove_token_observer(&tokens::batch_label(5));
    let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
    assert_eq!(ids, [old]);
}

/// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0 alone writes the label map under "_cb" and the id (0x0051A550):
/// `AddTokenObserver` 0x0051A3C0 writes it under its own label only (0x0051A468), so a new observer of its,
/// whatever id the count gives it, leaves an observer held under "_cb" and that id's digits found by its label.
#[test]
fn add_token_observer_with_id_0x0051a4a0_is_the_only_one_to_take_a_cb_label() {
    let mut observers = Observers::default();
    let second = 0x7FFF_FFFD;
    let first = observers.legacy(Some(tokens::batch_label(second)), "A.B");
    assert_eq!(observers.legacy(Some("x".into()), "C.D"), second);
    assert_eq!(observers.legacy(Some(tokens::batch_label(second)), "E.F"), first);
    assert_eq!(observers.list.len(), 2);
}

/// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: a new observer is refreshed at once (`Refresh` 0x005C7CE0,
/// 0x0051A56B): its first value is told without waiting out its delay.
#[test]
fn add_token_observer_with_id_0x0051a4a0_tells_a_new_observer_at_once() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 2.0);
    assert!(observers.list[0].token.is_unread());
}

/// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: an id held makes no observer; it takes the new path (0x0051A59D)
/// and the delay argument goes unused, so its delay and the time it has waited are kept.
#[test]
fn add_token_observer_with_id_0x0051a4a0_updates_a_held_ids_path_only() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 2.0);
    observers.add(5, "C.D".into(), 7.0);
    assert_eq!(observers.list.len(), 1);
    let o = &observers.list[0];
    assert_eq!(o.token.path(), "C.D");
    assert_eq!(o.token.delay(), 2.0);
    assert_eq!(o.label, Some(tokens::batch_label(5)));
}

/// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: an id held is refreshed (0x0051A5A4), so its value is told again
/// though it has not changed, without waiting out its delay.
#[test]
fn add_token_observer_with_id_0x0051a4a0_tells_a_held_id_again() {
    let mut observers = Observers::default();
    observers.add(5, "A.B".into(), 2.0);
    tell(&mut observers.list[0], "x");
    observers.add(5, "A.B".into(), 2.0);
    assert!(observers.list[0].token.is_unread());
}

/// A batch triple: id, token path, delay.
fn triple(id: f64, path: &str, delay: f64) -> [Value; 3] {
    [Value::Number(id), Value::String(path.into()), Value::Number(delay)]
}

/// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: a batch holding no whole triple (size 0, 1 or 2,
/// 0x0051A934) adds nothing and is not emptied (0x0051A936 jumps past the clear at 0x0051AB33).
#[test]
fn process_add_token_observer_batch_0x0051a8b0_leaves_a_batch_with_no_whole_triple() {
    let mut observers = Observers::default();
    assert_eq!(observers.process_add_token_observer_batch(&mut []), None);
    assert_eq!(
        observers.process_add_token_observer_batch(&mut [Value::Number(5.0)]),
        None
    );
    let mut two = [Value::Number(5.0), Value::String("A.B".into())];
    assert_eq!(observers.process_add_token_observer_batch(&mut two), None);
    assert!(observers.list.is_empty());
}

/// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: each whole triple with a string path adds its observer
/// (`AddTokenObserverWithID` 0x0051A4A0, 0x0051AAE4), in the batch's order.
#[test]
fn process_add_token_observer_batch_0x0051a8b0_adds_each_triple_in_order() {
    let mut observers = Observers::default();
    let mut batch = [triple(7.0, "A.B", 0.0), triple(5.0, "C.D", 0.0)].concat();
    assert_eq!(observers.process_add_token_observer_batch(&mut batch), Some(vec![7, 5]));
    let held: Vec<(i64, &str)> = observers.list.iter().map(|o| (o.id, o.token.path())).collect();
    assert_eq!(held, [(7, "A.B"), (5, "C.D")]);
}

/// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: a triple whose path is not a string (type 4, 0x0051AA65) is
/// passed over, and the triples after it are still read.
#[test]
fn process_add_token_observer_batch_0x0051a8b0_passes_over_a_triple_without_a_string_path() {
    let mut observers = Observers::default();
    let mut batch = vec![Value::Number(5.0), Value::Number(1.0), Value::Number(0.0)];
    batch.extend(triple(6.0, "C.D", 0.0));
    assert_eq!(observers.process_add_token_observer_batch(&mut batch), Some(vec![6]));
    let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
    assert_eq!(ids, [6]);
}

/// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: the id is cut toward zero (the FPU's rounding set to chop,
/// 0x0051AA2F, before FISTP), so 5.7 is 5, not 6.
#[test]
fn process_add_token_observer_batch_0x0051a8b0_cuts_the_id_toward_zero() {
    let mut observers = Observers::default();
    let mut batch = triple(5.7, "A.B", 0.0);
    assert_eq!(observers.process_add_token_observer_batch(&mut batch), Some(vec![5]));
    assert_eq!(observers.list[0].id, 5);
}

/// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: the triple's third value is the observer's delay, as a
/// float (0x0051AAD3).
#[test]
fn process_add_token_observer_batch_0x0051a8b0_gives_the_delay_as_a_float() {
    let mut observers = Observers::default();
    let mut batch = triple(5.0, "A.B", 0.1);
    observers.process_add_token_observer_batch(&mut batch);
    assert_eq!(observers.list[0].token.delay(), 0.1_f32);
}

/// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: only whole triples are read (the size divided by 3,
/// 0x0051A90F to 0x0051A91C): the values left over after the last are not.
#[test]
fn process_add_token_observer_batch_0x0051a8b0_reads_no_part_triple() {
    let mut observers = Observers::default();
    let mut batch = triple(5.0, "A.B", 0.0).to_vec();
    batch.extend([Value::Number(6.0), Value::String("C.D".into())]);
    assert_eq!(observers.process_add_token_observer_batch(&mut batch), Some(vec![5]));
    assert_eq!(observers.list.len(), 1);
}

/// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: a batch with a whole triple is emptied after (0x0051AB33),
/// even when no triple had a string path.
#[test]
fn process_add_token_observer_batch_0x0051a8b0_empties_a_batch_with_a_whole_triple() {
    let mut observers = Observers::default();
    let mut batch = [Value::Number(5.0), Value::Undefined, Value::Number(0.0)];
    assert_eq!(observers.process_add_token_observer_batch(&mut batch), Some(vec![]));
    assert!(observers.list.is_empty());
}

/// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0 hands a held id to `AddTokenObserverWithID` 0x0051A4A0,
/// which keeps its observer and delay and takes the new path (0x0051A59D): the batch's delay does not replace the
/// held one.
#[test]
fn process_add_token_observer_batch_0x0051a8b0_updates_a_held_id() {
    let mut observers = Observers::default();
    let mut first = triple(5.0, "A.B", 2.0);
    let mut second = triple(5.0, "C.D", 7.0);
    observers.process_add_token_observer_batch(&mut first);
    assert_eq!(observers.process_add_token_observer_batch(&mut second), Some(vec![5]));
    assert_eq!(observers.list.len(), 1);
    assert_eq!(observers.list[0].token.path(), "C.D");
    assert_eq!(observers.list[0].token.delay(), 2.0);
}

/// The observer told `text`, as a round leaves it.
fn tell(observer: &mut Observer, text: &str) {
    let walk = Walk {
        trail: 0,
        text: Some(text.to_owned()),
    };
    observer.token.update(walk, 0.0);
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
