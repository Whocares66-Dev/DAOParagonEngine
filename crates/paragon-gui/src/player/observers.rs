//! A movie's token observers (`GUI::ScaleformTokenObserver` 0x00524A80 and `GuiMovie`'s batch/legacy observer tables).

use paragon_core::gui::tokens;
use paragon_core::gui::tree::observer::TokenObserver;
use ruffle_core::external::Value;

/// A movie's token observer (`GUI::ScaleformTokenObserver` 0x00524A80): its id and label, held by the movie's record
/// (`GuiMovie` +0x84, +0x3C), and the watched path, whose telling is core's
/// ([`paragon_core::gui::tree::observer::TokenObserver`]).
pub(super) struct Observer {
    pub(super) id: i64,
    /// The label `AddTokenObserver` was given: the engine keys these observers by it (`ScaleformManager` +0x3C); none
    /// once another observer has taken the label's entry.
    pub(super) label: Option<String>,
    /// The label the observer was made with (`ScaleformTokenObserver` +0x80), kept when another takes its entry:
    /// `RemoveTokenObserverByID` 0x0051ABC0 erases the label map's entry under it, whichever observer holds it.
    made_as: Option<String>,
    pub(super) token: TokenObserver,
}

/// What the token observers keep (`TokenManager.AddTokenObserverBatchData`).
#[derive(Default)]
pub(super) struct Observers {
    /// In the order they were registered: a later one is told later in a batch (the quickbar's expansion is told after
    /// its screen width, and so ends as the game leaves it).
    pub(super) list: Vec<Observer>,
    /// How many observers `ExternalInterface.call("AddTokenObserver")` has added, whose ids the engine counts down from
    /// 0x7FFFFFFE.
    next_legacy: i64,
}

/// A batch triple's delay: a number, else (the movie's undefined `a_fUpdateDelay`) none.
fn delay_of(value: &Value) -> f32 {
    match value {
        Value::Number(n) if n.is_finite() => *n as f32,
        _ => 0.0,
    }
}

impl Observers {
    /// A new observer, or an old one's token changed (it keeps its place). `AddTokenObserver` (0x0051A3C0, DAOLib
    /// dev/GUI.md): a label already held gives its observer's id back and keeps the first path, the movie then storing
    /// the new callback under that id so that the earlier one goes quiet; it is resolved again, so a value is delivered
    /// at once (inferred: that the re-resolve delivers). Else a new observer, its id counting down from 0x7FFFFFFE
    /// (0x0051A109, 0x0051A414).
    pub(super) fn legacy(&mut self, label: Option<String>, path: &str) -> i64 {
        if let Some(label) = &label
            && let Some(held) = self.list.iter_mut().find(|o| o.label.as_ref() == Some(label))
        {
            held.token.refresh();
            return held.id;
        }
        self.next_legacy += 1;
        let id = 0x7FFF_FFFF - self.next_legacy;
        // A new observer under its own label and id, no delay (0x0051A440 to 0x0051A483). Not through `add`: that is
        // `AddTokenObserverWithID` 0x0051A4A0, which writes the label map under "_cb" and the id, as this function does
        // not.
        self.list.push(Observer {
            id,
            made_as: label.clone(),
            label,
            token: TokenObserver::new(path, 0.0),
        });
        id
    }

    /// `GuiMovie::RemoveTokenObserver` 0x0051AB70: the observer held under `label` (any one's, a batch observer's "_cb"
    /// and id too) is dropped, from the label's map and the id's (0x0051ABA0, 0x0051ABA8), so it is told nothing more
    /// and its id and label are free; a label not held does nothing.
    pub(super) fn remove_token_observer(&mut self, label: &str) {
        if let Some(at) = self.list.iter().position(|o| o.label.as_deref() == Some(label)) {
            self.list.remove(at);
        }
    }

    /// `GuiMovie::RemoveTokenObserverByID` 0x0051ABC0: the observer held under `id` is dropped from the id's map
    /// (0x0051ABF3), and the label map's entry under the label it was made with is erased (0x0051ABE7), whichever
    /// observer now holds it (a batch observer that took the label over keeps its id, no longer its label); an id not
    /// held does nothing.
    pub(super) fn remove_token_observer_by_id(&mut self, id: i64) {
        let Some(at) = self.list.iter().position(|o| o.id == id) else {
            return;
        };
        let gone = self.list.remove(at);
        for other in &mut self.list {
            if other.label.is_some() && other.label == gone.made_as {
                other.label = None;
            }
        }
    }

    /// `GuiMovie::DeleteTokenObserversByID` 0x00519230: every observer the id map holds is deleted, in the map's order
    /// (0x0051927D), and the map is emptied (its nodes erased at 0x0051929B, its size set to 0 at 0x005192A9), left as
    /// a new one is: an id held before is held no more, and may be added again. `GuiMovie::Reset` 0x0051A2F0 runs it on
    /// the movie's map (+0x84, 0x0051A38C) for a movie about to be destroyed. The count `legacy` keeps is not this
    /// map's and is left as it is.
    ///
    /// Not ported: an entry whose observer is null is passed over (0x00519274), which no entry is: only
    /// `AddTokenObserverWithID` 0x0051A4A0 writes them (0x0051A569), each a new observer. The checked iterator's
    /// `_invalid_parameter_noinfo` calls (0x00519253, 0x00519260, 0x0051926A) never run, the iterator being this map's
    /// own from its begin to its end. The engine's label map (+0x3C) is not this function's: `Reset`, its one caller,
    /// has emptied it just before (0x0051A35C); here the one list is both maps, so the labels go with it.
    pub(super) fn delete_token_observers_by_id(&mut self) {
        self.list.clear();
    }

    /// `GuiMovie::Reset` 0x0051A2F0, the token observers' part: the label map (+0x3C) is emptied (its list cleared at
    /// 0x0051A35C, its buckets made anew at 0x0051A376), then every observer is deleted and the id map (+0x84) emptied
    /// (`DeleteTokenObserversByID` 0x00519230, 0x0051A38C). No label and no id is held after, and each may be added
    /// again. The count `AddTokenObserver` 0x0051A3C0 gives its ids from (+0x98) is not written, so `next_legacy`
    /// stays. Here the one list is both maps, and deleting the observers empties both.
    ///
    /// Not ported: `RemoveFromRenderer` 0x005187F0 (0x0051A317) takes the view out of the renderer's list, which
    /// Paragon has none of: the host gives a closed movie no frame (see `pointer::hide_movie`). The `ScopedLock` on
    /// `g_observerMutex` (0x0051A327 to 0x0051A3A4, locked at 0x0051A352 when `g_graphics`' slot +0xF4 answers true)
    /// keeps the renderer's thread out while the maps change; these observers are on the one thread that owns the
    /// player, behind a `RefCell`. The 9 passed at 0x0051A36D and the 1s written to +0x5C and +0x60 (0x0051A386,
    /// 0x0051A389) are the hash map's own new state (bucket count, mask, max index), which a `Vec` has none of. The 0
    /// written to +0x38 (0x0051A395) is read by no one: each caller destroys the movie next (`RemoveUnshownMovies`
    /// 0x00515320 at 0x00515518, `StopAllMovies` 0x005151F0 at 0x0051525F).
    pub(super) fn reset(&mut self) {
        self.delete_token_observers_by_id();
    }

    /// `GuiMovie::ProcessRemoveTokenObserverBatch` 0x0051AC10: each id of `TokenManager.RemoveTokenObserverBatchData`,
    /// in order, has its observer removed (`RemoveTokenObserverByID` 0x0051ABC0, 0x0051AD3B). Answers whether the batch
    /// held anything, so that the movie's variable is emptied (0x0051AD6B); an empty batch is left as it is
    /// (0x0051AC79).
    pub(super) fn process_remove_token_observer_batch(&mut self, batch: &[Value]) -> bool {
        for value in batch {
            if let Value::Number(n) = value {
                self.remove_token_observer_by_id(*n as i64);
            }
        }
        !batch.is_empty()
    }

    /// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: `TokenManager.AddTokenObserverBatchData` read as whole
    /// triples of id, token path and delay (its size divided by 3, rounded down, 0x0051A90F to 0x0051A91C, is the
    /// loop's count). Each triple whose path is a string (type 4, 0x0051AA65) adds or updates its observer
    /// (`AddTokenObserverWithID` 0x0051A4A0, 0x0051AAE4), the id cut toward zero (the FPU's rounding set to chop,
    /// 0x0051AA2F) and the delay made a float (0x0051AAD3); the others are passed over. Answers the ids added, in
    /// order, and so that the batch is emptied after (its size set to 0, 0x0051AB33); a batch holding no whole triple
    /// answers none and is left as it is (0x0051A936).
    ///
    /// Not ported: only the low dword of the cut id is kept (0x0051AA42), so an id below 0 or past 0xFFFFFFFF would
    /// wrap; the ids are the movie's own count of its callbacks, none of which is either, and the id stays an `i64`
    /// as every observer's is here. The id's and the delay's types are not looked at (the double at +8 is read whatever
    /// the value is, 0x0051AA20 and 0x0051AACB), so one that is no number would be read from bytes that are not a
    /// number's: the movie's id is always a number, and a triple without one is passed over here; a delay that is no
    /// number (the movie's undefined `a_fUpdateDelay`) is none (`delay_of`). The scratch vector the array is copied
    /// into (+0xC4, resized at 0x0051A948, filled through the view's slot +0x40 at 0x0051A9C3) and its bounds checks
    /// with their default value (0x00C313D0) are how the exe reads the array, which here is the slice; the view's
    /// reference released after each use (slot +0x4) is Rust's ownership.
    pub(super) fn process_add_token_observer_batch(&mut self, batch: &mut [Value]) -> Option<Vec<i64>> {
        if batch.len() < 3 {
            return None;
        }
        let (triples, _) = batch.as_chunks_mut::<3>();
        let mut ids = Vec::with_capacity(triples.len());
        for triple in triples {
            if let [Value::Number(id), Value::String(path), delay] = triple {
                let id = id.trunc() as i64;
                self.add(id, std::mem::take(path), delay_of(delay));
                ids.push(id);
            }
        }
        Some(ids)
    }

    /// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: an id held (`HasTokenObserverWithID` 0x005191E0, 0x0051A4DC)
    /// keeps its observer, label, delay and wait, takes the new path (0x0051A59D; this branch never loads the delay
    /// argument) and is refreshed (0x0051A5A4), so its value is told again. An id not held gets a new observer of the
    /// path and delay (0x0051A538), put in the label map under "_cb" and the id (0x0051A550) and in the id map
    /// (0x0051A569), and refreshed (0x0051A56B). The label map's `operator[]` overwrites the entry: an observer
    /// `AddTokenObserver` 0x0051A3C0 had put under that same label is no longer found by it, and stays held under its
    /// own id. Here the one list is both maps, so that observer's `label` is taken from it.
    ///
    /// Not ported: the id returned (0x0051A5A9), which neither caller reads (`ProcessAddTokenObserverBatch` 0x0051A8B0
    /// overwrites EAX after 0x0051AAE4, `GuiExternal::AddTokenObserverWithID` 0x0051CEA0 answers its own copy). The
    /// null observer of a failed `operator new` (0x0051A521) and the null check on a held one (0x0051A597), which only
    /// that failure could store: Rust aborts there. An observer whose label was taken over keeps the label it was made
    /// with (`made_as`, +0x80), which `RemoveTokenObserverByID` 0x0051ABC0 erases.
    pub(super) fn add(&mut self, id: i64, path: String, delay: f32) {
        if let Some(entry) = self.list.iter_mut().find(|o| o.id == id) {
            entry.token.retarget(path);
        } else {
            let label = tokens::batch_label(id);
            for other in &mut self.list {
                if other.label.as_ref() == Some(&label) {
                    other.label = None;
                }
            }
            self.list.push(Observer {
                id,
                made_as: Some(label.clone()),
                label: Some(label),
                token: TokenObserver::new(path, delay),
            });
        }
    }
}
