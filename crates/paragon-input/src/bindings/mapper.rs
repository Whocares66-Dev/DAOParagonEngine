use super::action_keys::MOD_ACTION_PREFIX;
use super::event::{mapping_state, state_trigger};
use super::{ActionKeys, Event, KeyMessage, Remapping, merge_event};
use crate::modes::InputModes;
use crate::tables::{REGISTRATIONS, Registration, Trigger};
use crate::word::Modifiers;
use std::collections::{BTreeSet, HashMap};

/// Vanilla messages that stay active during a modal mod keymap so the modal's Scaleform UI still receives mouse input.
fn is_gui_pointer_message(text: &str) -> bool {
    text.starts_with("GUICursor") || text == "CursorMovedMessage"
}

/// One message entry: its text, sent when its key's event comes.
#[derive(Clone, Debug, Default)]
pub struct Mapper {
    /// By the event's word with its modifiers (+0x14).
    exact: HashMap<Event, Vec<&'static str>>,
    /// By the word without them, for entries keyed whatever is held (+0x38).
    any: HashMap<Event, Vec<&'static str>>,
    /// Mod-registered custom actions triggered on press, keyed by exact event word + modifiers:
    /// `(name, section, keymap)`.
    custom_exact: HashMap<Event, Vec<(String, String, Option<String>)>>,
}

impl Mapper {
    /// The mapper as the actions' keys make it. An action's entry is filed under its key put with the entry's state
    /// (`GroupedInputs::SetKey` 0x00893A40 hands each of the slot's mapper entries the key, and
    /// `InputMapper::SetMappingValue` 0x0087D5A0 files the entry again under [`merge_event`] of the key and the entry's
    /// state, storing both): the event the key's own device makes, so a keyboard key given to a wheel's mapping sends
    /// its text on the key's press, and the wheel given to a key's mapping on a notch. A key the state cannot go with
    /// merges to none and none, an entry no event reaches.
    ///
    /// Left: the exe merges with the state the entry holds, which is the last merge's, not the registered one, so an
    /// entry once merged to none (a key its action refuses, which only `LoadFromConfig` 0x00895783 can give it, with no
    /// `IsKeyValid` asked) takes no later key until the keys are cleared. Here each build merges with the registered
    /// state; for every pair that does not merge to none the two give the same entry.
    pub fn build(keys: &ActionKeys) -> Self {
        let mut m = Self::default();
        for r in REGISTRATIONS {
            match *r {
                Registration::Message { action, trigger, text } => {
                    for slot in 0..2 {
                        let (word, state) = merge_event(keys.get(action, slot), mapping_state(action, trigger));
                        if word.is_none() {
                            continue;
                        }
                        if let Some(trigger) = state_trigger(state) {
                            m.exact.entry(Event { word, trigger }).or_default().push(text);
                        }
                    }
                }
                Registration::FixedMessage {
                    key,
                    trigger,
                    text,
                    any_modifiers,
                } => {
                    let map = if any_modifiers { &mut m.any } else { &mut m.exact };
                    let word = if any_modifiers { key.with(Modifiers::NONE) } else { key };
                    map.entry(Event { word, trigger }).or_default().push(text);
                }
                _ => {}
            }
        }
        for spec in keys.custom_actions() {
            for slot in 0..2 {
                let word = keys.get_custom(&spec.name, slot);
                if word.is_none() {
                    continue;
                }
                m.custom_exact
                    .entry(Event {
                        word,
                        trigger: Trigger::Press,
                    })
                    .or_default()
                    .push((spec.name.clone(), spec.section.clone(), spec.keymap.clone()));
            }
        }
        m
    }

    /// The message texts an event sends, in the order they were registered.
    pub fn texts(&self, event: Event) -> impl Iterator<Item = &'static str> + '_ {
        self.lists(event).flatten().copied()
    }

    /// The event's two lists as `InputMapper::Dispatch` (0x0087D690) hands them on: the word's with its modifiers
    /// (0x0087D7CF), then the word's without (0x0087D8A6).
    fn lists(&self, event: Event) -> impl Iterator<Item = &Vec<&'static str>> {
        let bare = Event {
            word: event.word.with(Modifiers::NONE),
            ..event
        };
        [self.exact.get(&event), self.any.get(&bare)].into_iter().flatten()
    }

    /// `InputMapper::CollectMessages` (0x0087C950), over each of the event's [lists](Self::lists) in turn: its texts in
    /// order, each kept only if the groups on let it through (`InputModes::AllowsText` 0x0088F430, the test at
    /// 0x0087CA39); a barred text is passed over and the walk goes on to the next (0x0087CA9F). A text let through
    /// whose name the binding registry has no class for ([`KeyMessage::from_text`] none, `Messages::FromBindingText`
    /// 0x007957D0 null) ends its list's walk (0x0087CA4E); the next list is still walked.
    pub fn collect_messages<'a>(
        &'a self,
        event: Event,
        modes: &'a InputModes,
    ) -> impl Iterator<Item = &'static str> + 'a {
        self.lists(event).flat_map(|list| {
            list.iter()
                .copied()
                // Improvement over the exe. The analog targeting binding starts with a space.
                // Gate the same name the message parser reads.
                .filter(|text| modes.allows_text(text.trim_start()))
                .take_while(|text| KeyMessage::from_text(text).is_some())
        })
    }

    /// `InputMapper::Dispatch` (0x0087D690), the frame's events taken whole. While a key is waited for (the mapper's
    /// remapping byte +0x5C, read once as the dispatch begins, 0x0087D6F4) each event goes out raw and ungated
    /// (`RawInputMessage`, 0x0087D9A5) to the remap ([`Remapping::raw_input`]) and none sends a message. Else each
    /// event's texts are gated ([`Self::collect_messages`]) against the groups as they stand when the dispatch begins:
    /// every event is mapped before any message is handled, so a message that changes the mode or the groups does not
    /// change what the same frame's other keys send.
    pub fn dispatch(
        &self,
        events: &[Event],
        modes: &InputModes,
        remapping: &mut Remapping,
        keys: &mut ActionKeys,
    ) -> Dispatched {
        let mut dispatched = Dispatched::default();
        if remapping.is_on() {
            for event in events {
                dispatched.remapped |= remapping.raw_input(keys, event.word);
            }
        } else {
            let modal_active = keys.has_active_keymap();
            let active_sections: BTreeSet<&str> = if modal_active {
                keys.custom_actions()
                    .filter(|spec| spec.keymap.as_deref().is_some_and(|km| keys.is_keymap_active(km)))
                    .map(|spec| spec.section.as_str())
                    .collect()
            } else {
                BTreeSet::new()
            };
            for event in events {
                if modal_active {
                    let mut modal_hit = false;
                    if let Some(entries) = self.custom_exact.get(event) {
                        for (name, _, keymap) in entries {
                            if let Some(km) = keymap
                                && keys.is_keymap_active(km)
                            {
                                let gate = format!("{MOD_ACTION_PREFIX}{name}");
                                if modes.allows_text(&gate) {
                                    dispatched.custom_actions.push(name.clone());
                                    modal_hit = true;
                                }
                            }
                        }
                        // Allow the active modal section's own global toggle (e.g. Photo Cam's F8)
                        // while blocking all other mods' global bindings and all vanilla keybindings.
                        if !modal_hit {
                            for (name, section, keymap) in entries {
                                if keymap.is_none() && active_sections.contains(section.as_str()) {
                                    let gate = format!("{MOD_ACTION_PREFIX}{name}");
                                    if modes.allows_text(&gate) {
                                        dispatched.custom_actions.push(name.clone());
                                        modal_hit = true;
                                    }
                                }
                            }
                        }
                    }
                    if modal_hit {
                        continue;
                    }
                    dispatched.messages.extend(
                        self.collect_messages(*event, modes)
                            .filter(|text| is_gui_pointer_message(text)),
                    );
                    continue;
                }
                dispatched.messages.extend(self.collect_messages(*event, modes));
                if let Some(entries) = self.custom_exact.get(event) {
                    for (name, _, keymap) in entries {
                        if keymap.is_none() {
                            let gate = format!("{MOD_ACTION_PREFIX}{name}");
                            if modes.allows_text(&gate) {
                                dispatched.custom_actions.push(name.clone());
                            }
                        }
                    }
                }
            }
        }
        dispatched
    }
}

/// What a frame's key events came to ([`Mapper::dispatch`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dispatched {
    /// The message texts the gate let through, in the events' order, each event's in its lists' order.
    pub messages: Vec<&'static str>,
    /// Mod-registered custom action names whose keys fired and passed the active `InputModes` gate.
    pub custom_actions: Vec<String>,
    /// The remap set a key on an action: the actions' keys changed, and the mapper and bindings are to be built again.
    pub remapped: bool,
}

#[cfg(test)]
mod tests;
