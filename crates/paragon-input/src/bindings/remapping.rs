use super::{ActionKeys, Report};
use crate::tables::Action;
use crate::word::{InputWord, Modifiers, mouse};
use std::collections::HashMap;

/// DirectInput's left Windows key (dinput.h's `DIK_LWIN`).
const DIK_LWIN: u16 = 0xDB;
/// DirectInput's right Windows key (`DIK_RWIN`).
const DIK_RWIN: u16 = 0xDC;
/// DirectInput's Apps (menu) key (`DIK_APPS`).
const DIK_APPS: u16 = 0xDD;
/// The raw inputs `HandleRawInput` (0x00894ED0) passes over, their modifiers stripped first (`StripModifiers`
/// 0x008805F0): the mouse's left and right buttons (0x00894F47, 0x00894F72) and the left and right Windows keys and the
/// Apps key (0x00894F9D, 0x00894FC8, 0x00894FF3).
const REFUSED_RAW_INPUTS: [InputWord; 5] = [
    InputWord::mouse(mouse::LEFT),
    InputWord::mouse(mouse::RIGHT),
    InputWord::key(DIK_LWIN),
    InputWord::key(DIK_RWIN),
    InputWord::key(DIK_APPS),
];

/// The Controls tab's remapping (`GroupedInputMappings`): the action waiting for a key, each action's two remapping
/// flags, and the last report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remapping {
    /// The action being remapped (its name at +0xBC). The mapper's remapping byte (+0x5C), which has each of the
    /// frame's events sent as a raw input in place of its messages (`InputMapper::Dispatch` 0x0087D6F4), is set and
    /// cleared with it.
    waiting: Option<Action>,
    /// Each action's `RemappingPrimary` (+0x58) and `RemappingSecondary` (+0x68), which the screen shows as waiting.
    flags: HashMap<Action, [bool; 2]>,
    /// `RemappingError` (+0x94): the last remap's report, none before the first.
    pub error: Option<Report>,
}

/// A message of the Controls tab's (`Messages::RegisterText<EnableKeyRemappingMessage>` 0x0078C420 and
/// `<DisableKeyRemappingMessage>` 0x0078C5A0): `InputMappings.EnableKeyRemappingMessage <action> <slot>` from a key's
/// button (DAOLib dev/GUI.md, "The key list"), `InputMappings.DisableKeyRemappingMessage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemapMessage {
    /// The action named (the message's +4) and the slot (+0x20).
    Enable {
        action: Action,
        slot: i32,
    },
    Disable,
}

impl RemapMessage {
    /// The message a movie's text is, none for any other. A name no action of the game's has is none: the exe's
    /// `GetAction` would answer nothing for the handler to use, which the movie's 50 names never ask.
    pub fn parse(message: &str) -> Option<Self> {
        let mut words = message.split_whitespace();
        match words.next()? {
            "InputMappings.EnableKeyRemappingMessage" => {
                let name = words.next()?;
                let action = Action::ALL.into_iter().find(|a| a.name() == name)?;
                let slot = words.next().and_then(|s| s.parse().ok()).unwrap_or(0);
                Some(Self::Enable { action, slot })
            }
            "InputMappings.DisableKeyRemappingMessage" => Some(Self::Disable),
            _ => None,
        }
    }
}

impl Remapping {
    /// Whether a key is waited for: the mapper's remapping byte (+0x5C).
    pub fn is_on(&self) -> bool {
        self.waiting.is_some()
    }

    /// The action's `RemappingPrimary` (slot 0) or `RemappingSecondary` (slot 1).
    pub fn flag(&self, action: Action, slot: usize) -> bool {
        self.flags.get(&action).is_some_and(|f| f[slot])
    }

    /// The message's handler.
    pub fn handle(&mut self, message: RemapMessage) {
        match message {
            RemapMessage::Enable { action, slot } => self.enable(action, slot),
            RemapMessage::Disable => self.disable(),
        }
    }

    /// `HandleMessage_EnableKeyRemappingMessage` (0x008947F0): the mapper's byte set, the action kept as the one
    /// waiting, and its `RemappingPrimary` set for slot 0 (0x0089483D) or its `RemappingSecondary` for 1 (0x0089486D);
    /// any other slot sets neither. An earlier action's flag is left as it was.
    pub fn enable(&mut self, action: Action, slot: i32) {
        self.waiting = Some(action);
        if let Ok(slot @ 0..=1) = usize::try_from(slot) {
            self.flags.entry(action).or_default()[slot] = true;
        }
    }

    /// `HandleMessage_DisableKeyRemappingMessage` (0x00894880): the waiting action's two flags cleared (0x008948AD,
    /// 0x008948CF), then the mapper's byte and the name.
    pub fn disable(&mut self) {
        if let Some(action) = self.waiting.take() {
            self.flags.insert(action, [false, false]);
        }
    }

    /// `HandleRawInput` (0x00894ED0): one of the frame's events while remapping, `word` its key with the modifiers
    /// held. Nothing unless an action waits (0x00894F05) and the word less its modifiers is none of
    /// `REFUSED_RAW_INPUTS`; else the key goes to the waiting action's slot 0 if its `RemappingPrimary` is set, else
    /// slot 1 (0x0089501B), through `SetKey` with its report (0x00895030). A key set ends the remapping
    /// (`DisableKeyRemappingMessage`, 0x00895055); a key refused leaves it waiting. True where a key was set.
    pub fn raw_input(&mut self, keys: &mut ActionKeys, word: InputWord) -> bool {
        let Some(action) = self.waiting else {
            return false;
        };
        if REFUSED_RAW_INPUTS.contains(&word.with(Modifiers::NONE)) {
            return false;
        }
        let slot = if self.flag(action, 0) { 0 } else { 1 };
        let Some(report) = keys.set_key(action, slot, word) else {
            return false;
        };
        self.error = Some(report);
        self.disable();
        true
    }
}

#[cfg(test)]
mod tests;
