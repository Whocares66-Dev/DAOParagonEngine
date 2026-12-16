//! A conversation's file read from the install into core's plain file (`paragon_core::conversation::file`): opened as
//! `Conversation::Open` (0x007EF310) opens it, parsed by paragon-formats' conversation reader, and each line's fields
//! copied over, a field the file lacks as the exe's `ConversationFile` getters take it (`paragon_formats::conversation`
//! names each).

use paragon_core::conversation::file::{Check, ConversationFile, FileLine};
use paragon_formats::conversation::{Conversation, Kind, Line, PlotCheck};
use paragon_formats::gff4::NULL;
use std::sync::Arc;

/// The ConversationLineAnimation the game's files write for a line that plays none.
const NO_ANIMATION: u32 = u32::MAX;

/// The value a plot check's test takes where the check lacks it: `LineCondPlotTest` (0x007EF7D0),
/// `GetLineActionPlotTest` (0x007EFA90) and `EndPlotTest` (0x007EF210) read it with the default 1.
const TEST_DEFAULT: u8 = 1;

/// The conversation `name` from the install: none where it does not open (no name, no resource, no conversation header)
/// or does not parse, with the reason for the caller's log.
pub fn read(install: &paragon_assets::Index, name: &str) -> Result<Arc<ConversationFile>, String> {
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
        voice_bank: c.voice_bank.clone().unwrap_or_default(),
        end: check_of(c.end.as_ref()),
    }
}

/// A byte the exe tests against 0, 0 where the line lacks it.
fn set(byte: Option<u8>) -> bool {
    byte.unwrap_or(0) != 0
}

fn line_of(l: &Line) -> FileLine {
    let animation = l.animation.unwrap_or(0);
    FileLine {
        player: l.kind == Kind::Player,
        text: l.text.as_ref().map_or(NULL, |t| t.strref),
        inline_text: l
            .text
            .as_ref()
            .and_then(|t| (!t.text.is_empty()).then(|| t.text.clone())),
        speaker: l.speaker.clone().unwrap_or_default(),
        listener: l.listener.clone().unwrap_or_default(),
        icon: l.icon.unwrap_or(0),
        condition: check_of(l.condition.as_ref()),
        action: check_of(l.action.as_ref()),
        children: l.children.clone(),
        fast_path: set(l.fast_path),
        skip: set(l.skip),
        ambient: set(l.ambient),
        no_vo_in_game: set(l.no_vo_in_game),
        revert_animation: set(l.revert_animation),
        visibility: l.visibility.unwrap_or(0),
        animation: (animation != NO_ANIMATION).then_some(animation),
        // A value of 0 leaves the object as it is (`ApplyLineActiveSwitches` 0x007F0620).
        switches: l
            .switches
            .iter()
            .filter(|s| s.value.unwrap_or(0) != 0)
            .map(|s| (s.tag.clone().unwrap_or_default(), s.value.unwrap_or(0)))
            .collect(),
        cutscene: l.cut.is_some(),
    }
}

/// A check, or a check the file lacks, as the exe reads its every field with its default.
fn check_of(c: Option<&PlotCheck>) -> Check {
    let c = c.cloned().unwrap_or_default();
    Check {
        plot: c.plot.unwrap_or_default(),
        flag: c.flag.unwrap_or(0),
        test: c.test.unwrap_or(TEST_DEFAULT),
        script: c.script.unwrap_or_default(),
        parameter: c.parameter.unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_formats::plot::LocalisedString;

    #[test]
    fn line_of_preserves_embedded_inline_text_and_omits_empty() {
        let embedded = Line {
            kind: Kind::Npc,
            text: Some(LocalisedString {
                strref: 431_222,
                text: "Ah, a casteless. Perfect.".to_owned(),
            }),
            speaker: None,
            listener: None,
            icon: None,
            visibility: None,
            ambient: None,
            condition: None,
            action: None,
            cut: None,
            animation: None,
            skip: None,
            fast_path: None,
            no_vo_in_game: None,
            revert_animation: None,
            slide_show_texture: None,
            stage_name: None,
            stage_at_current_location: None,
            children: Vec::new(),
            switches: Vec::new(),
        };
        let fl = line_of(&embedded);
        assert_eq!(fl.text, 431_222);
        assert_eq!(fl.inline_text.as_deref(), Some("Ah, a casteless. Perfect."));

        let strref_only = Line {
            text: Some(LocalisedString {
                strref: 12345,
                text: String::new(),
            }),
            ..embedded
        };
        let fl2 = line_of(&strref_only);
        assert_eq!(fl2.text, 12345);
        assert_eq!(fl2.inline_text, None);
    }
}
