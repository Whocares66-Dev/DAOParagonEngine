//! The tutorial control as the movie reads it (`Tutorials.*`): the entries with their strings resolved, a path below
//! them and the list's size. Moved from the app's ui/tutorials.rs (#392); the control itself is
//! [`crate::gui::tutorials`].

/// A tutorial as the movie reads it: its strings resolved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub title: String,
    pub text: String,
    pub codex: String,
}

/// The tutorial control as the movie reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub enabled: bool,
    pub entries: Vec<Entry>,
    /// `Tutorials.TrainingStep`, the control's +0x8C ([`crate::gui::tutorials::TutorialControl::training_step`]).
    pub training_step: i32,
}

/// A path below `Tutorials`: the three members `TutorialControl::TutorialControl` (0x006939E0) files in its token by
/// name (slots 0xC and 0x14 of the node at +0x1C), `TutorialList` (+0x58, 0x00693AD5), `Enabled` (+0x74, 0x00693B36)
/// and `TrainingStep` (+0x8C, 0x00693B95), and the list's `TutorialList.<i>.<field>`.
pub fn get(view: &View, rest: &[&str]) -> Option<String> {
    use super::openers::{flag, index};
    match rest {
        ["Enabled"] => Some(flag(view.enabled)),
        ["TrainingStep"] => Some(view.training_step.to_string()),
        // The list's token: its length and head, so a change wakes the movie's observer.
        ["TutorialList"] => Some(format!(
            "{}:{}",
            view.entries.len(),
            view.entries.first().map_or("", |e| e.codex.as_str())
        )),
        ["TutorialList", i, field] => {
            let e = view.entries.get(index(i)?)?;
            match *field {
                "Title" => Some(e.title.clone()),
                "Text" => Some(e.text.clone()),
                "CodexResRef" => Some(e.codex.clone()),
                _ => None,
            }
        }
        [name] if name.starts_with("Disable") => Some("0".into()),
        _ => None,
    }
}

/// The list's size, for `GetNumMembers("Tutorials.TutorialList")`.
pub fn count(view: &View, path: &str) -> Option<usize> {
    (path == "Tutorials.TutorialList").then_some(view.entries.len())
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
            ..View::default()
        };
        assert_eq!(get(&view, &["Enabled"]).as_deref(), Some("1"));
        assert_eq!(get(&view, &["TutorialList", "1", "Text"]).as_deref(), Some("Page two"));
        assert_eq!(count(&view, "Tutorials.TutorialList"), Some(2));
        let before = get(&view, &["TutorialList"]);
        view.entries.remove(0);
        assert_ne!(get(&view, &["TutorialList"]), before);
    }
}
