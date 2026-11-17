//! A conversation's file read from the install into core's plain file (`paragon_core::conversation::file`): opened as
//! `Conversation::Open` (0x007EF310) opens it, parsed by DAOLib's `ConversationFile`, and each line's fields copied over.

use daolib_sys::{Conversation, ConversationLine, PlotCheck};
use paragon_core::conversation::file::{Check, ConversationFile, FileLine};
use std::sync::Arc;

/// The conversation `name` from the install: none where it does not open (no name, no resource, no conversation header)
/// or does not parse, with the reason for the caller's log.
pub fn read(install: &daolib_sys::Index, name: &str) -> Result<Arc<ConversationFile>, String> {
    let bytes =
        paragon_core::conversation::file::open(name, |resource| install.read(resource).ok()).ok_or_else(|| {
            format!("conversation {name:?} does not open (no name, no resource or no conversation header)")
        })?;
    let parsed = Conversation::parse(&bytes).map_err(|e| format!("conversation {name:?}: {e}"))?;
    Ok(Arc::new(file_of(name, &parsed)))
}

/// The parsed conversation as core's file, named without its extension.
pub fn file_of(name: &str, c: &Conversation) -> ConversationFile {
    ConversationFile {
        name: name.strip_suffix(".dlg").unwrap_or(name).to_owned(),
        lines: c.lines.iter().map(|l| l.as_ref().map(line_of)).collect(),
        starts: c.starts.clone(),
        voice_bank: c.voice_bank.clone(),
        end: check_of(&c.end),
    }
}

fn line_of(l: &ConversationLine) -> FileLine {
    FileLine {
        player: l.player,
        text: l.text,
        speaker: l.speaker.clone(),
        listener: l.listener.clone(),
        icon: l.icon,
        condition: check_of(&l.condition),
        action: check_of(&l.action),
        children: l.children.clone(),
        fast_path: l.fast_path,
        skip: l.skip,
        ambient: l.ambient,
        no_vo_in_game: l.no_vo_in_game,
        revert_animation: l.revert_animation,
        visibility: l.visibility,
        animation: l.animation,
        switches: l.switches.clone(),
        cutscene: l.cutscene,
    }
}

fn check_of(c: &PlotCheck) -> Check {
    Check {
        plot: c.plot.clone(),
        flag: c.flag,
        test: c.test,
        script: c.script.clone(),
        parameter: c.parameter,
    }
}
