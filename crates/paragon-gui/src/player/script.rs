//! Script variable access, sticky clip variables, method invocation, and per-frame token observer delivery for [`Gui`].

use super::Gui;
use crate::bridge;
use crate::sticky::{self, SetType};
use paragon_core::gui::tokens::{self, Pending};
use paragon_core::gui::tree::observer::Walk;
use ruffle_core::external::Value;

/// Borrowed target-clip slice for `SetVariable` (`FUN_00933870` + `sticky::needs_clip`), avoiding the owned `String`
/// allocations of `sticky::split_path` on the hot path.
fn clip_target(path: &str) -> Option<&str> {
    if !sticky::needs_clip(path) {
        return None;
    }
    match path.find(':').or_else(|| path.rfind('.')) {
        Some(at) => {
            let end = if at > 0 && path.as_bytes()[at - 1] == b'/' {
                at - 1
            } else {
                at
            };
            Some(&path[..end])
        }
        None if path.contains('/') => Some(path),
        None => None,
    }
}

/// The token's value now: a missing path or blank string is the engine's empty string (as `ECString::Empty` in
/// Scaleform's `BatchTokenReplacementValues`), which Ruffle SWF 8 would turn into the 4-character string `"null"` if
/// passed unmarked (`bridge.as` `daoSet` strips a leading character 1 so ActionScript receives `""`). Leaving `None`
/// unmarked delivered `"null"` to empty party picker slots (`PartyPicker.SelectedPartyMember.N.Portrait`), making
/// `a_sPortrait.length > 0` true and showing the gray `PortraitBg_mc` over the black empty-slot frame.
fn token_text(told: Option<&str>) -> String {
    match told {
        Some(text) if text.trim().is_empty() => {
            let mut out = String::with_capacity(1 + text.len());
            out.push(char::from(1));
            out.push_str(text);
            out
        }
        Some(text) => text.to_owned(),
        None => String::from(char::from(1)),
    }
}

fn value_list(value: Value) -> Vec<Value> {
    match value {
        Value::List(items) => items,
        _ => Vec::new(),
    }
}

impl Gui {
    /// `FUN_00958480`, a clip made at a path with variables kept for it: the engine sets them as the clip is made; here
    /// a path that resolves after it did not (Ruffle has no hook on a clip's creation) is the clip made. The variables
    /// not permanent are dropped as they are set; a permanent one is set again for the next clip made there.
    pub(super) fn apply_sticky(&mut self) {
        if self.sticky.is_empty() {
            return;
        }
        for path in self.sticky.paths() {
            if !self.resolves(&path) {
                self.appeared.remove(&path);
                continue;
            }
            if !self.appeared.insert(path.clone()) {
                continue;
            }
            for (name, value) in self.sticky.resolve(&path) {
                let mut full = String::with_capacity(path.len() + 1 + name.len());
                full.push_str(&path);
                full.push('.');
                full.push_str(&name);
                self.dirty = true;
                self.call_bridge(bridge::SET, [Value::String(full), value]);
            }
        }
    }

    /// Whether a path resolves in the movie (`FUN_00930D20`, the target `GFxMovieRoot::SetVariable` 0x0095A3B0 needs):
    /// `daoGet` answers something. Check `hasOwnProperty("")` first so plain ActionScript objects (`TokenManager`,
    /// `FloatyLayer`, `SharedLibrary.SharedMap`) answer a boolean in O(1) instead of recursively serializing the
    /// entire object graph through `Value::from_avm1` only to discard it. A clip crosses the external interface as
    /// null, so a clip is detected by its `_target` string property.
    pub fn resolves(&mut self, path: &str) -> bool {
        if matches!(
            self.call_bridge(
                bridge::INVOKE,
                [
                    Value::String(path.into()),
                    Value::String("hasOwnProperty".into()),
                    Value::String(String::new()),
                ],
            ),
            Value::Bool(_)
        ) {
            return true;
        }
        let mut target_prop = String::with_capacity(path.len() + "._target".len());
        target_prop.push_str(path);
        target_prop.push_str("._target");
        if matches!(
            self.call_bridge(bridge::GET, [Value::String(target_prop)]),
            Value::String(_)
        ) {
            return true;
        }
        !matches!(self.get_variable(path), Value::Undefined | Value::Null)
    }

    /// The token observers' round, as the engine does it each frame: `RemoveTokenObserverBatchData` first, then
    /// `AddTokenObserverBatchData` ([id, token, delay] triples, emptied), then every observer whose value has changed
    /// is delivered in `BatchTokenReplacementCallbackIDs` and `BatchTokenReplacementValues`, and
    /// `TokenManager.PerformBatchTokenReplacements()` is invoked. `walk` is the data tree: what a path's walk reaches,
    /// the notices on its way and the value's text, none for a path that is not there (the movie then gets an empty
    /// string). `dt` is the frame's seconds, which an observer with a
    /// delay waits out. Returns how many values were delivered.
    ///
    /// The movie's side of the engine's: `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0 and
    /// `ProcessRemoveTokenObserverBatch` 0x0051AC10 read `TokenManager.AddTokenObserverBatchData` and
    /// `RemoveTokenObserverBatchData` (triples of id, path, delay; ids); `AddTokenObserverWithID` 0x0051A4A0 makes or
    /// updates the observer under the id (`HasTokenObserverWithID` 0x005191E0), `RemoveTokenObserver` 0x0051AB70 and
    /// `RemoveTokenObserverByID` 0x0051ABC0 drop one, `QueueTokenValue` 0x00519AA0 keeps the pending ids and values (a
    /// later value of a pending id overwrites it), and `DeliverTokens` 0x00519B00 sets
    /// `TokenManager.BatchTokenReplacementCallbackIDs` and `BatchTokenReplacementValues` and invokes
    /// `TokenManager.PerformBatchTokenReplacements`. `GuiMovie::Reset` 0x0051A2F0 drops them all
    /// (`DeleteTokenObserversByID` 0x00519230), as a closed screen's `Gui` does when it is dropped. `HasTokenObserver`
    /// 0x00519340 is the label lookup `legacy` makes.
    pub fn pump_tokens<T>(
        &mut self,
        dt: f32,
        mut lock_tree: impl FnMut() -> T,
        mut walk: impl FnMut(&T, &str) -> Walk,
    ) -> usize {
        let removed = value_list(self.get_variable("TokenManager.RemoveTokenObserverBatchData"));
        let mut added = value_list(self.get_variable("TokenManager.AddTokenObserverBatchData"));
        if self
            .shared
            .observers
            .borrow_mut()
            .process_remove_token_observer_batch(&removed)
        {
            self.set_variable("TokenManager.RemoveTokenObserverBatchData", Value::List(Vec::new()));
        }
        // The batch's triples: id, token path, delay (0x0051A8B0).
        let ids = self
            .shared
            .observers
            .borrow_mut()
            .process_add_token_observer_batch(&mut added);
        if let Some(ids) = ids {
            self.set_variable("TokenManager.AddTokenObserverBatchData", Value::List(Vec::new()));
            let observers = self.shared.observers.borrow();
            let mut traces = self.shared.traces.borrow_mut();
            for id in ids {
                if let Some(observer) = observers.list.iter().find(|o| o.id == id) {
                    traces.push(format!("observe {id} {}", observer.token.path()));
                }
            }
        }
        let mut pending = Pending::default();
        {
            let mut observers = self.shared.observers.borrow_mut();
            if !observers.list.is_empty() {
                // Hold the tree lock once across the read-only observer scan, then release it before invoking
                // ActionScript callbacks (which may re-enter the host and lock the tree themselves).
                let tree = lock_tree();
                // Each observer's look (`TokenStringObserver::UpdateAll` 0x005C6430): told, it queues its value
                // (`OnTokenChanged` 0x00524BA0); the frame's time counts toward a delay here.
                for observer in &mut observers.list {
                    if observer.token.update(walk(&tree, observer.token.path()), dt) {
                        pending.queue_token_value(observer.id, token_text(observer.token.told()));
                    }
                }
            }
        }
        tokens::deliver_tokens(&mut pending, |ids, values, pending| {
            let ids: Vec<Value> = ids.iter().map(|id| Value::Number(*id as f64)).collect();
            let values: Vec<Value> = values.iter().map(|v| Value::String(v.clone())).collect();
            self.set_variable("TokenManager.BatchTokenReplacementCallbackIDs", Value::List(ids));
            self.set_variable("TokenManager.BatchTokenReplacementValues", Value::List(values));
            self.invoke("TokenManager", "PerformBatchTokenReplacements", &[]);
            // A movie's callbacks may add observers: each queues its first value, which the next round gives.
            let mut more = value_list(self.get_variable("TokenManager.AddTokenObserverBatchData"));
            let Some(ids) = self
                .shared
                .observers
                .borrow_mut()
                .process_add_token_observer_batch(&mut more)
            else {
                return;
            };
            self.set_variable("TokenManager.AddTokenObserverBatchData", Value::List(Vec::new()));
            if !ids.is_empty() {
                let mut observers = self.shared.observers.borrow_mut();
                let tree = lock_tree();
                for id in ids {
                    if let Some(observer) = observers.list.iter_mut().find(|o| o.id == id)
                        && observer.token.update(walk(&tree, observer.token.path()), 0.0)
                    {
                        pending.queue_token_value(observer.id, token_text(observer.token.told()));
                    }
                }
            }
        })
    }

    /// The engine setting a variable in the movie (`GFxMovieView::SetVariable`), by its path (`_root.a.b`).
    pub fn set_variable(&mut self, path: &str, value: Value) {
        self.set_variable_typed(path, value, SetType::Normal);
    }

    /// [`Self::set_variable`], answering whether the set took (its clip resolved).
    pub fn set_variable_took(&mut self, path: &str, value: Value) -> bool {
        self.set_variable_typed(path, value, SetType::Normal)
    }

    /// Enforces a host-owned property value on a Flash clip without caching state in Rust:
    /// reads the live value first (read-only, does not dirty rendering) and only writes (and dirties)
    /// when the clip exists and Flash differs or recreated/reset it. Returns whether the clip now holds `value`.
    pub fn enforce_variable(&mut self, path: &str, value: Value) -> bool {
        let current = self.get_variable(path);
        if current == value {
            return true;
        }
        if matches!(current, Value::Undefined) {
            return false;
        }
        self.set_variable_typed(path, value, SetType::Normal)
    }

    /// `GFxMovieRoot::SetVariable(path, value, setType)` (0x0095A3B0): the set is tried; its answer is whether it took
    /// (a path with a ':', '/' or '.' needs the clip it names to resolve, `FUN_00930D20`; a plain name always takes). A
    /// set that did not take is logged for a normal set (0x0093DA90's "Error: SetVariable failed: can't resolve the
    /// path"), and kept for the clip's making when `setType` is pending or permanent; a permanent set is kept whether
    /// it took or not (0x0095A4AE, 0x0095A4B3).
    pub fn set_variable_typed(&mut self, path: &str, value: Value, set_type: SetType) -> bool {
        let took = clip_target(path).is_none_or(|target| self.resolves(target));
        let kept = sticky::keeps(took, set_type);
        if took {
            if kept {
                self.sticky.keep(path, value.clone(), set_type);
            }
            self.dirty = true;
            self.call_bridge(bridge::SET, [Value::String(path.to_owned()), value]);
            // A clip already there is not made again: its path is seen from now.
            if kept && let Some((key, _)) = sticky::sticky_key(path) {
                self.appeared.insert(key);
            }
        } else {
            if set_type == SetType::Normal {
                self.shared
                    .traces
                    .borrow_mut()
                    .push(format!("Error: SetVariable failed: can't resolve the path \"{path}\""));
            }
            if kept {
                self.sticky.keep(path, value, set_type);
            }
        }
        took
    }

    /// `GetVariable`.
    pub fn get_variable(&mut self, path: &str) -> Value {
        self.call_bridge(bridge::GET, [Value::String(path.into())])
    }

    /// `Invoke`: `method` of the object at `object` (`TokenManager`, `_root`) is called with `args` (up to six).
    pub fn invoke(&mut self, object: &str, method: &str, args: &[Value]) -> Value {
        self.dirty = true;
        self.call_bridge(
            bridge::INVOKE,
            [Value::String(object.into()), Value::String(method.into())]
                .into_iter()
                .chain(args.iter().cloned()),
        )
    }

    pub(super) fn call_bridge(&mut self, name: &str, args: impl IntoIterator<Item = Value>) -> Value {
        let value = {
            let mut player = self.player.lock().unwrap();
            let value = player.call_internal_interface(name, args);
            // `Player::call_internal_interface` does not drain `action_queue`, leaving actions queued by the
            // call (e.g. `Construct`/`onLoad`/frame-1 init on `attachMovie` children) deferred until a later
            // tick. Drain them immediately so newly attached clips initialize before subsequent host calls.
            player.mutate_with_update_context(|context| {
                ruffle_core::Player::run_actions(context);
            });
            value
        };
        self.executor.run();
        value
    }
}

#[cfg(test)]
mod tests {
    use super::token_text;

    #[test]
    fn missing_and_blank_tokens_are_marked_so_ruffle_swf8_delivers_empty_string_not_null() {
        assert_eq!(token_text(None), "\u{0001}");
        assert_eq!(token_text(Some("")), "\u{0001}");
        assert_eq!(token_text(Some("   ")), "\u{0001}   ");
        assert_eq!(token_text(Some("portrait_player")), "portrait_player");
    }
}
