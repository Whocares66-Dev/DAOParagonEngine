//! The engine's side of a movie: its fscommands and ExternalInterface calls answered (GuiFSCommand, GuiExternal).

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::ui::gui::dispatch::{Cx, dispatch};
use crate::ui::gui::lend::Lend;

use bevy::prelude::*;
use paragon_core::gui::tree::Tree;
use paragon_gui::player::{ExternalValue, Host, Reply};
use paragon_plugin::gui::{ModScaleform, ScaleformReply, ScaleformValue};
use std::sync::{Arc, Mutex};

pub(super) fn external_to_scaleform(v: &ExternalValue) -> ScaleformValue {
    match v {
        ExternalValue::Undefined => ScaleformValue::Undefined,
        ExternalValue::Null => ScaleformValue::Null,
        ExternalValue::Bool(b) => ScaleformValue::Bool(*b),
        ExternalValue::Number(n) => ScaleformValue::Number(*n),
        ExternalValue::String(s) => ScaleformValue::String(s.clone()),
        ExternalValue::List(items) => ScaleformValue::List(items.iter().map(external_to_scaleform).collect()),
        ExternalValue::Object(_) => ScaleformValue::Undefined,
    }
}

pub(crate) fn scaleform_to_external(v: ScaleformValue) -> ExternalValue {
    match v {
        ScaleformValue::Undefined => ExternalValue::Undefined,
        ScaleformValue::Null => ExternalValue::Null,
        ScaleformValue::Bool(b) => ExternalValue::Bool(b),
        ScaleformValue::Number(n) => ExternalValue::Number(n),
        ScaleformValue::String(s) => ExternalValue::String(s),
        ScaleformValue::List(items) => ExternalValue::List(items.into_iter().map(scaleform_to_external).collect()),
    }
}

pub(super) fn scaleform_to_reply(reply: ScaleformReply) -> Reply {
    Reply(scaleform_to_external(reply.0), reply.1.map(scaleform_to_external))
}

mod external;
mod fscommand;
mod tables;
#[cfg(test)]
mod tests;

/// `GuiFSCommand::SetCursor` 0x0051C420: the movie's cursor (+0xE4, 0x0051C474) becomes the command's whole argument as
/// it is, empty included, in place of what it last asked for; no other movie's is touched and nothing is answered.
pub(crate) fn gui_fs_command_set_cursor(tree: &mut Tree, movie: &str, args: &str) {
    if let Some(cursor) = tree.cursors.get_mut(movie) {
        if cursor != args {
            cursor.clear();
            cursor.push_str(args);
        }
    } else {
        tree.cursors.insert(movie.to_owned(), args.to_owned());
    }
}

/// `GuiFSCommand::QuitGame` 0x0051BB50: `EclipseGame::Shutdown` (0x004031F0) on the game, whatever the arguments,
/// nothing answered. The exit is asked for ([`quit_asked`] sends the app's exit, with the exit code 0 `s_exitCode`
/// holds, 0x004031FF), and the profile is written on it (`profile::write_at_exit`, 0x004031FA → 0x0048A030).
pub(crate) fn gui_fs_command_quit_game(tree: &mut Tree) {
    tree.quit = true;
}

/// `GuiExternal::SendMessage` 0x0051C800: with a value and the first a string (0x0051C829, 0x0051C832), the message
/// `BuildSendMessage` makes of them (0x0051C83B; core's `messages::from_values`), if it makes one (0x0051C855, 0x0051C859),
/// is handed to `send` before the call returns (`Messages::Send` 0x004D20C0 at 0x0051C85D, which runs the handler
/// inside the call); the function is void, so nothing is answered. Left: the release of the exe's message (0x0051C87C;
/// the text is dropped here), and `BuildSendMessage`'s token for the path before the last dot (0x00524EEB..0x00524F08:
/// no message without a token and its target), which Paragon's handlers do not have: they take their target from the
/// text.
pub(crate) fn gui_external_send_message(args: &[ExternalValue], send: impl FnOnce(&str)) -> ExternalValue {
    use paragon_core::gui::panels::messages::{Value, from_values};
    let values: Vec<_> = args
        .iter()
        .map(|arg| match arg {
            ExternalValue::String(s) => Value::String(s.clone()),
            ExternalValue::Bool(b) => Value::Bool(*b),
            ExternalValue::Number(n) => Value::Number(*n),
            _ => Value::Other,
        })
        .collect();
    if let Some(message) = from_values(&values) {
        send(&message);
    }
    ExternalValue::Undefined
}

/// The engine's side of a movie.
pub(super) struct Hook {
    pub(super) install: Arc<paragon_assets::Index>,
    pub(super) talks: Talks,
    pub(super) tree: SharedTree,
    pub(super) calls: Arc<Mutex<Vec<String>>>,
    pub(super) messages: Arc<Mutex<Vec<String>>>,
    /// The interface sounds the movie asked for (`PlayGUISound`).
    pub(super) sounds: crate::audio::gamesound::InterfaceSounds,
    /// The movie's context fscommands, for the input's groups (input/contexts.rs).
    pub(super) contexts: crate::input::contexts::ContextCommands,
    pub(super) movie: String,
    /// `dialog_tags` (table 143): DialogTag, MarkupTag, in row order.
    pub(super) tags: Arc<[(String, String)]>,
    /// What the movie's call may reach (see [`Lend`]).
    pub(super) lend: Lend,
    /// The movie's time scale (`GuiMovie` +0x30), shared with its [`Movie`], whose step runs at it.
    pub(super) time_scale: Arc<Mutex<f32>>,
    /// Composable mod Scaleform `ExternalInterface` / `fscommand` handler registry.
    pub(super) scaleform: Option<ModScaleform>,
    /// Shared bridge for native Scaleform `_global.Gamepad` ExternalInterface callbacks.
    pub(super) gamepad: crate::input::controller::GamepadGuiBridge,
}

/// Maximum number of diagnostic GUI call lines retained in `GuiCalls`.
const MAX_GUI_CALLS: usize = 256;

impl Hook {
    /// Returns the live install index from [`Talks`] (which updates in place on campaign switches),
    /// falling back to the movie's initial install snapshot when `Talks` has no index.
    pub(super) fn current_install(&self) -> Arc<paragon_assets::Index> {
        self.talks.index().unwrap_or_else(|| self.install.clone())
    }

    fn log(&self, line: String) {
        debug!("gui {}: {line}", self.movie);
        let mut calls = self.calls.lock().unwrap();
        if calls.len() >= MAX_GUI_CALLS {
            let drop_count = calls.len() + 1 - MAX_GUI_CALLS;
            calls.drain(..drop_count);
        }
        calls.push(line);
    }

    /// The text of the attribute a `GetValue`/`GetString`/`GetNumber` path names (`TokenManager::Find` 0x005C6E80),
    /// none for a path the tree lacks, which is logged the first time it is asked for.
    fn tree_value(&self, name: &str, path: &str) -> Option<String> {
        if path == "Scaleform.Platform" && !paragon_core::gui::controller::movie_uses_console_platform(&self.movie) {
            return Some("PC".to_owned());
        }
        let mut tree = self.tree.lock();
        if let Some(text) = tree.get(path) {
            return Some(text);
        }
        if !tree.missing.contains(path) {
            tree.missing.insert(path.to_owned());
            drop(tree);
            self.log(format!("{name} {path}: nothing"));
        }
        None
    }

    /// A movie's message sent (`Messages::Send` 0x004D20C0), by the fscommand's text or `GuiExternal::SendMessage`'s
    /// values (0x0051C800) made into the same text.
    fn send_message(&self, message: &str) {
        // Answered as it is sent, as the engine's `Messages::Send` is: the movie reads the result on its next line.
        let tree = &self.tree;
        let handled = self.lend.with(|lent| {
            dispatch(
                &mut Cx {
                    tree,
                    world: &mut lent.world,
                    install: &self.current_install(),
                    cache: &mut lent.cache,
                    talks: &self.talks,
                    job: &mut lent.job,
                    chargen: &mut lent.chargen,
                },
                message,
            )
        });
        if handled != Some(true) {
            self.messages.lock().unwrap().push(message.to_owned());
        }
    }
}

impl Host for Hook {
    fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
        self.handle_fscommand(name, args)
    }

    fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
        self.handle_external(name, args)
    }
}
