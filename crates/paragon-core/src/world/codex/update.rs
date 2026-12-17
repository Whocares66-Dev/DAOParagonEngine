use crate::game::Game;
use crate::scripting::event_types::codex_updated;

/// The event `UpdateCodexEntry` queues to the module (the type stored at CScriptEvent +0, 0x006F45xx: 100), string 0
/// the entry's resref, int 0 whether it was just unlocked, int 1 its name's strref and int 2 the text's.
pub const CODEX_UPDATED_EVENT: i32 = codex_updated::KIND;

/// What an update asks the host to raise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodexAlert {
    /// `AddCodexAlert(resref, 0)`: the entry changed, or was unlocked without a banner.
    Entry,
    /// `AddUberCodexAlert(resref, name text)`: the banner of a newly unlocked entry, asked for with `uber`.
    Banner,
}

/// The result of `UpdateCodexEntry` for the host, which reads it as a message.
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct CodexUpdate {
    pub resref: String,
    /// Whether the entry was locked before.
    pub was_locked: bool,
    /// The entry's name string, for the banner's text.
    pub name: u32,
    pub alert: Option<CodexAlert>,
}

/// `Journal::UpdateCodexEntry` (0x006F42D0) updates the codex and with `notify` queues event 100 to the
/// module (`AddEventDeltaTime(0, 0, module, module, 10, event)`, 0x006F4xxx) with the resref, whether the entry was
/// just unlocked, the entry's name string id and the text's. The alert it asks for is returned for the host to
/// raise. The exe sends the event only when the client app's +0x1AC is set (unread; here: a module exists).
pub fn update_codex_entry(
    game: &mut Game<'_>,
    resref: &str,
    flag: usize,
    text: u32,
    updated: bool,
    notify: bool,
    uber: bool,
) -> Option<CodexUpdate> {
    let (was_locked, name) = game
        .world
        .plots_mut()
        .journal
        .codex
        .set_entry_description(resref, flag, text, updated)?;
    let update = CodexUpdate {
        resref: resref.to_owned(),
        was_locked,
        name,
        alert: notify.then_some(if was_locked && uber {
            CodexAlert::Banner
        } else {
            CodexAlert::Entry
        }),
    };
    // `AddCodexAlert` does nothing in game mode 9 (the loading mode, 0x00629D00); the banner has no such test.
    let loading = game.world.game_mode_controller().mode() == crate::gui::GameMode::Loading;
    if update.alert == Some(CodexAlert::Banner) || (update.alert.is_some() && !loading) {
        game.world.tell(update.clone());
    }
    if notify {
        let module = game.world.module();
        let mut e = crate::scripting::events::EventData::from_creator(CODEX_UPDATED_EVENT, module);
        e.data.set(codex_updated::RESREF, update.resref.clone());
        e.data.set(codex_updated::WAS_LOCKED, i32::from(was_locked));
        e.data.set(codex_updated::NAME, name as i32);
        e.data.set(codex_updated::TEXT, text as i32);
        game.world.add_event_now(module, e);
    }
    Some(update)
}

#[cfg(test)]
mod tests;
