//! The `[Launcher]` options of `paragon.ini` that the game's own Video tab edits too: an edit there waits for OK, which
//! saves it, and Cancel or a close drops it.

use std::collections::HashMap;
use std::path::Path;

use bevy::ecs::component::Mutable;
use bevy::prelude::*;

use super::native_options::write_launcher_value;

/// A saved value, and the Options screen's edit of it until OK.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drafted<T> {
    saved: T,
    draft: Option<T>,
    /// Set when OK changes the value, until the display has been given it.
    changed: bool,
}

impl<T: Copy + PartialEq> Drafted<T> {
    pub const fn new(saved: T) -> Self {
        Self {
            saved,
            draft: None,
            changed: false,
        }
    }

    pub const fn saved(&self) -> T {
        self.saved
    }

    /// Makes the edit the value, answering it where it differs from the old.
    fn commit(&mut self) -> Option<T> {
        let next = self.draft.take().filter(|&next| next != self.saved)?;
        self.saved = next;
        self.changed = true;
        Some(next)
    }

    /// Whether OK has changed the value since this was last asked.
    pub const fn take_changed(&mut self) -> bool {
        std::mem::replace(&mut self.changed, false)
    }
}

/// An option the Video tab edits, kept in the resource that acts on it. Its control reads and writes a token, the text
/// under [`Self::KEY`] in `Tree::mod_options`.
pub(crate) trait LauncherOption: Resource<Mutability = Mutable> {
    type Value: Copy + PartialEq;
    const KEY: &'static str;
    const DEFAULT: Self::Value;

    fn value(&self) -> &Drafted<Self::Value>;
    fn value_mut(&mut self) -> &mut Drafted<Self::Value>;
    fn token(value: Self::Value) -> String;
    fn parse_token(raw: &str) -> Option<Self::Value>;
    /// The value `paragon.ini` keeps, or `None` (the key removed) for the default.
    fn ini_value(value: Self::Value) -> Option<String>;
    /// Told of a new value once OK has saved it.
    fn committed(&mut self) {}
}

type Tokens = HashMap<String, String>;

fn show_saved<T: LauncherOption>(option: &T, tokens: &mut Tokens) {
    let token = T::token(option.value().saved());
    if tokens.get(T::KEY) != Some(&token) {
        tokens.insert(T::KEY.to_owned(), token);
    }
}

fn set_draft<T: LauncherOption>(ecs: Option<&mut World>, tokens: &mut Tokens, value: T::Value) {
    tokens.insert(T::KEY.to_owned(), T::token(value));
    if let Some(mut option) = ecs.and_then(World::get_resource_mut::<T>) {
        option.value_mut().draft = Some(value);
    }
}

/// Takes the control's edit, answering whether `key` is this option's.
pub(crate) fn edit<T: LauncherOption>(ecs: Option<&mut World>, tokens: &mut Tokens, key: &str, raw: &str) -> bool {
    if key != T::KEY {
        return false;
    }
    if let Some(value) = T::parse_token(raw) {
        set_draft::<T>(ecs, tokens, value);
    }
    true
}

/// Restore Defaults: the default as an edit, which waits for OK like any other.
pub(crate) fn restore<T: LauncherOption>(ecs: Option<&mut World>, tokens: &mut Tokens) {
    set_draft::<T>(ecs, tokens, T::DEFAULT);
}

/// OK: the edit made the value, and saved where it is a new one.
pub(crate) fn commit<T: LauncherOption>(ecs: &mut World, tokens: &mut Tokens, options_file: Option<&Path>) {
    let Some(mut option) = ecs.get_resource_mut::<T>() else {
        return;
    };
    if let Some(value) = option.value_mut().commit() {
        write_launcher_value(options_file, T::KEY, T::ini_value(value).as_deref());
        option.committed();
    }
    show_saved(&*option, tokens);
}

/// The screen's show and every close: the edit dropped, answering whether it differed from the saved value.
pub(crate) fn discard<T: LauncherOption>(ecs: &mut World, tokens: &mut Tokens) -> bool {
    let Some(mut option) = ecs.get_resource_mut::<T>() else {
        return false;
    };
    let value = option.value_mut();
    let differed = value.draft.take().is_some_and(|draft| draft != value.saved);
    show_saved(&*option, tokens);
    differed
}

/// Keeps the control on the saved value while no edit is pending.
pub(crate) fn sync<T: LauncherOption>(option: Option<&T>, tokens: &mut Tokens) {
    if let Some(option) = option.filter(|option| option.value().draft.is_none()) {
        show_saved(option, tokens);
    }
}
