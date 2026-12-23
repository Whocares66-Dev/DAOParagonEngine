//! Script variable access, sticky clip variables, method invocation, and per-frame token observer delivery for [`Gui`].

use super::Gui;
use crate::bridge;
use crate::sticky::{self, SetType};
use paragon_core::gui::tokens::{self, Pending};
use paragon_core::gui::tree::observer::Walk;
use ruffle_core::external::Value;

/// The token's value now: a missing path maps to the empty string (as `ECString::Empty` in Scaleform's
/// `BatchTokenReplacementValues`); Ruffle preserves empty and whitespace-only strings natively via
/// `with_preserve_empty_external_strings(true)`.
fn token_text(told: Option<&str>) -> String {
    told.unwrap_or_default().to_owned()
}

fn value_list(value: Value) -> Vec<Value> {
    match value {
        Value::List(items) => items,
        _ => Vec::new(),
    }
}

/// Root frames selected by armycontrol.gfx's UpdateArmyControl. The expansion sets share
/// the original frames, so switching between the two IDs keeps the same buttons.
#[derive(PartialEq, Eq)]
enum ArmyLayout {
    Hidden,
    Army,
    Shapeshift,
}

fn army_layout(set: Option<&str>) -> ArmyLayout {
    match set {
        Some("1" | "10") => ArmyLayout::Army,
        Some("2" | "11") => ArmyLayout::Shapeshift,
        _ => ArmyLayout::Hidden,
    }
}

impl Gui {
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

    /// OpenMovie (0x00514B10) starts the scene through Rewind (0x00518E00) before the first Step's
    /// observer scan. Ruffle must run frame one before this call. Collect the subscriptions the
    /// scene just registered so its first draw uses the game's values (including BookBack's ShowBlack).
    pub fn start_scene_from_game(&mut self) {
        // Improvement over the exe (A75). Hide the fixed 1024x768 fade that leaves a black box on wider displays.
        // It has no visibility token. Keep the setting for each placement, including Previous.
        if matches!(self.get_variable("_root.Filename"), Value::String(name) if name.eq_ignore_ascii_case("chargen")) {
            self.set_variable_typed("_root.Black_mc._visible", Value::Bool(false), SetType::Permanent);
        }
        self.invoke("_root", "StartSceneFromGame", &[]);
        self.process_observer_batches();
    }

    /// Part of `GuiMovie::Step` (0x0051ADA0, the movie driver's `step`): after the advance,
    /// `ProcessRemoveTokenObserverBatch` 0x0051AC10 then `ProcessAddTokenObserverBatch` 0x0051A8B0 read
    /// `TokenManager.RemoveTokenObserverBatchData` (ids) and `AddTokenObserverBatchData` (triples of id, path, delay)
    /// and empty them; `AddTokenObserverWithID` 0x0051A4A0
    /// makes or updates the observer under the id (`HasTokenObserverWithID` 0x005191E0) and `RemoveTokenObserverByID`
    /// 0x0051ABC0 drops one. Only a step reads the batches: what a callback adds while its tokens are delivered waits
    /// for the movie's next step, and a movie not stepped (hidden) reads none.
    pub fn process_observer_batches(&mut self) {
        // A modal can hide a movie before its first frame installs daoGet.
        if !self.shared.getter_registered.get() {
            return;
        }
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
    }

    /// The token observers' round, as the engine does it each frame: every observer whose value has changed is
    /// delivered in `BatchTokenReplacementCallbackIDs` and `BatchTokenReplacementValues`, and
    /// `TokenManager.PerformBatchTokenReplacements()` is invoked. `walk` is the data tree: what a path's walk reaches,
    /// the notices on its way and the value's text, none for a path that is not there (the movie then gets an empty
    /// string). `dt` is the frame's seconds, which an observer with a delay waits out. Returns how many values were
    /// delivered.
    ///
    /// The movie's side of the engine's: `QueueTokenValue` 0x00519AA0 keeps the pending ids and values (a later value
    /// of a pending id overwrites it), and `DeliverTokens` 0x00519B00 sets
    /// `TokenManager.BatchTokenReplacementCallbackIDs` and `BatchTokenReplacementValues` and invokes
    /// `TokenManager.PerformBatchTokenReplacements`; it reads no registration of the movie's
    /// (`process_observer_batches` is the step's). `GuiMovie::Reset` 0x0051A2F0 drops them
    /// all (`DeleteTokenObserversByID` 0x00519230), as a closed screen's `Gui` does when it is dropped.
    /// `HasTokenObserver` 0x00519340 is the label lookup `legacy` makes.
    pub fn pump_tokens<T>(
        &mut self,
        dt: f32,
        mut lock_tree: impl FnMut() -> T,
        mut walk: impl FnMut(&T, &str) -> Walk,
    ) -> usize {
        // Leave observers unread until their movie can receive the first batch.
        if !self.shared.getter_registered.get() {
            return 0;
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
                // ArmyControl replaces its buttons on a frame change. Ruffle can resolve a removed
                // clip by path to its replacement. An old ArmyId callback then sets m_nArmyId before
                // FinalizeInstance, so the new callback sees the same ID and skips UpdateHealth.
                // Retire just the outgoing button subscriptions before assembling this batch.
                if self.army_control
                    && let Some(set) = observers
                        .list
                        .iter()
                        .find(|o| o.token.path() == "ArmyControl.ActionSet")
                    && army_layout(set.token.told()) != army_layout(walk(&tree, set.token.path()).text.as_deref())
                {
                    observers
                        .list
                        .retain(|o| !o.token.path().starts_with("ArmyControl.Armies."));
                }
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
            self.dirty = true;
            self.call_bridge(bridge::DELIVER_TOKENS, []);
            // Callbacks may register or retarget observers directly via AddTokenObserver / AddTokenObserverWithID
            // (0x0051A3C0 / 0x0051A4A0), which call Refresh() immediately and queue into the next round of
            // GuiMovie::DeliverTokens (0x00519B00, up to 11 rounds).
            let mut observers = self.shared.observers.borrow_mut();
            if observers.list.iter().any(|o| o.token.is_unread()) {
                let tree = lock_tree();
                for observer in &mut observers.list {
                    if observer.token.is_unread() && observer.token.update(walk(&tree, observer.token.path()), 0.0) {
                        pending.queue_token_value(observer.id, token_text(observer.token.told()));
                    }
                }
            }
        })
    }

    /// The engine setting a variable in the movie (`GFxMovieView::SetVariable`), by its path (`_root.a.b`),
    /// answering whether the set took (its clip resolved).
    pub fn set_variable(&mut self, path: &str, value: Value) -> bool {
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
        // `bridge::SET` (`daoSet`) runs AS2 `set(p, v)` and returns `undefined` with no resolution status;
        // pre-checking `resolves(target)` via `sticky::split_path` (`FUN_00933870`) avoids dirtying the movie or
        // invoking `daoSet` (and draining `action_queue`) on unresolved paths, and ensures `SetType::Permanent`
        // entries are stored before `daoSet` runs.
        let took = sticky::split_path(path).is_none_or(|(target, _)| self.resolves(target));
        let kept = sticky::keeps(took, set_type);
        if took {
            if kept {
                self.shared.sticky.borrow_mut().keep(path, value.clone(), set_type);
            }
            self.dirty = true;
            self.call_bridge(bridge::SET, [Value::String(path.to_owned()), value]);
        } else {
            if set_type == SetType::Normal {
                self.shared
                    .traces
                    .borrow_mut()
                    .push(format!("Error: SetVariable failed: can't resolve the path \"{path}\""));
            }
            if kept {
                self.shared.sticky.borrow_mut().keep(path, value, set_type);
            }
        }
        took
    }

    /// `GetVariable`.
    pub fn get_variable(&mut self, path: &str) -> Value {
        self.call_bridge(bridge::GET, [Value::String(path.into())])
    }

    /// `Invoke`: `method` of the object at `object` (`TokenManager`, `_root`) is called with exactly `args`
    /// (`GuiMovie::Invoke` 0x00518850).
    pub fn invoke(&mut self, object: &str, method: &str, args: &[Value]) -> Value {
        self.dirty = true;
        self.call_bridge(
            bridge::INVOKE,
            [Value::String(object.into()), Value::String(method.into())]
                .into_iter()
                .chain(args.iter().cloned()),
        )
    }

    /// Recomputes aligned layouts across `_root` and all descendants. Uses BioWare's `MovieUtils.UpdateAllLayouts()`
    /// verbatim for PC (`safe_zone >= 1.0`), and preserves `safe_zone` (e.g. `0.85` for console HUD/screens) via
    /// `SceneManager.SetSafeZone(safe_zone)` + `MovieUtils.ForAllDescendants` otherwise.
    pub fn update_all_layouts(&mut self, safe_zone: f64) {
        if safe_zone >= 1.0 {
            self.invoke("MovieUtils", "UpdateAllLayouts", &[]);
            return;
        }
        self.dirty = true;
        self.call_bridge(bridge::UPDATE_LAYOUTS, [Value::Number(safe_zone)]);
    }

    /// Locates a named `MovieClip` anywhere under `_root` (including inside unnamed parent sprites) and returns its
    /// ActionScript dot-path (e.g. `_level0.instance2.instance5.GameButton0_mc`), preferring visible instances.
    pub fn find_clip_path(&mut self, name: &str) -> Option<String> {
        match self.call_bridge(bridge::FIND_CLIP, [Value::String(name.to_owned())]) {
            Value::String(path) if !path.is_empty() => Some(path),
            _ => None,
        }
    }

    /// Returns unique ActionScript dot-paths of direct child `MovieClip`s under `path`.
    pub fn child_clip_paths(&mut self, path: &str) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        value_list(self.call_bridge(bridge::CHILD_CLIPS, [Value::String(path.to_owned())]))
            .into_iter()
            .filter_map(|v| match v {
                Value::String(s) if !s.is_empty() && seen.insert(s.clone()) => Some(s),
                _ => None,
            })
            .collect()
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
    fn missing_and_blank_tokens_deliver_plain_empty_and_whitespace_strings() {
        assert_eq!(token_text(None), "");
        assert_eq!(token_text(Some("")), "");
        assert_eq!(token_text(Some("   ")), "   ");
        assert_eq!(token_text(Some("portrait_player")), "portrait_player");
    }
}
