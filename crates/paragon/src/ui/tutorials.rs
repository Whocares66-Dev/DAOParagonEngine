//! The tutorial boxes (#162): what popuplayer.gfx reads of the engine's tutorial control, and its Consume.
//!
//! The rules are paragon-script's (`tutorials.rs`, `world.interface.tutorials`): a tutorial plot's flag adds its pages
//! (SetPlotFlag's tail, AddTutorial), ConsumeTutorial takes the head or all, and the control's enabled and paused flags
//! follow the game mode (DAOLib PLOTS.md:22). The movie's PopupLayer (lib-agent-2's FFDec listing) observes the token
//! `Tutorials.TutorialList` and `Tutorials.Enabled`; while the list has entries and Enabled is not 0 it shows the head's
//! `Tutorials.TutorialList.0.Title`, `.Text` and `.CodexResRef`, and its Next / Close send `Tutorials.ConsumeTutorial` with
//! 0 (the head) or 1 (all). The token observers are served by value each frame, so the list's own value changes with the
//! list (its length and head), which wakes the movie as the engine's change notice does.

use crate::conversation::dialogue::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;

/// A tutorial as the movie reads it: its strings resolved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub title: String,
    pub text: String,
    pub codex: String,
}

/// The tutorial control as the movie reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub enabled: bool,
    pub entries: Vec<Entry>,
}

/// The tree's copy of the world's tutorial control, each frame.
pub fn refresh(world: Res<ScriptWorld>, tree: Res<SharedTree>, talks: Res<Talks>) {
    let control = &world.0.interface.tutorials;
    let text = |id: u32| {
        if id == u32::MAX {
            String::new()
        } else {
            talks.string(id).unwrap_or_default()
        }
    };
    let view = View {
        enabled: control.enabled,
        entries: control
            .entries
            .iter()
            .map(|t| Entry {
                title: text(t.title),
                text: text(t.text),
                codex: t.codex.clone(),
            })
            .collect(),
    };
    let mut t = tree.0.lock().unwrap();
    if t.tutorials != view {
        t.tutorials = view;
    }
}

/// A path below `Tutorials` (`Enabled`, `TutorialList`, `TutorialList.<i>.<field>`); `TrainingStep` is the tree's own.
pub fn get(view: &View, rest: &[&str]) -> Option<String> {
    match rest {
        ["Enabled"] => Some(u8::from(view.enabled).to_string()),
        // The list's token: its length and head, so a change wakes the movie's observer.
        ["TutorialList"] => Some(format!(
            "{}:{}",
            view.entries.len(),
            view.entries.first().map_or("", |e| e.codex.as_str())
        )),
        ["TutorialList", i, field] => {
            let e = view.entries.get(i.parse::<usize>().ok()?)?;
            match *field {
                "Title" => Some(e.title.clone()),
                "Text" => Some(e.text.clone()),
                "CodexResRef" => Some(e.codex.clone()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The list's size, for `GetNumMembers("Tutorials.TutorialList")`.
pub fn count(view: &View, path: &str) -> Option<usize> {
    (path == "Tutorials.TutorialList").then_some(view.entries.len())
}

/// `Tutorials.ConsumeTutorial <0 | 1>`: the head or the whole list, as the engine's handler (0x00693630); the tree's copy
/// follows on the next refresh.
pub fn consume(world: &mut ScriptWorld, mode: i32) {
    world
        .0
        .interface
        .tutorials
        .consume(paragon_script::tutorials::Consume::of(mode));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_reads_by_index_and_its_token_changes_with_it() {
        let mut view = View {
            enabled: true,
            entries: vec![
                Entry {
                    title: "Combat Basics".into(),
                    text: "Page one".into(),
                    codex: "plt_tut_combat_basic".into(),
                },
                Entry {
                    title: "Combat Basics".into(),
                    text: "Page two".into(),
                    codex: "plt_tut_combat_basic".into(),
                },
            ],
        };
        assert_eq!(get(&view, &["Enabled"]).as_deref(), Some("1"));
        assert_eq!(get(&view, &["TutorialList", "1", "Text"]).as_deref(), Some("Page two"));
        assert_eq!(count(&view, "Tutorials.TutorialList"), Some(2));
        let before = get(&view, &["TutorialList"]);
        view.entries.remove(0);
        assert_ne!(get(&view, &["TutorialList"]), before);
    }
}
