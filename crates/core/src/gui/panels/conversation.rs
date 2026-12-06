//! The conversation and the cutscene as their movies read them: the line spoken, the slideshow's picture and the
//! replies below `Conversation` (the conversation scene's data), and the subtitle below `Cutscene`. The replies' list
//! has an empty text of its own and tells its observers when the replies change (lists.rs).

use crate::gui::tree::Tree;

impl Tree {
    /// A path below `Conversation`: blank while no conversation is up.
    pub(crate) fn conversation_path(&self, rest: &[&str]) -> Option<String> {
        let c = self.conversation.as_ref();
        let reply = |n: &str| c?.responses.get(n.parse::<usize>().ok()?);
        match rest {
            ["NPCLine"] => Some(c.map_or_else(String::new, |c| c.line.clone())),
            ["Picture"] => Some(c.map_or_else(String::new, |c| c.picture.clone())),
            ["Responses"] => Some(String::new()),
            ["Responses", n, "Text"] => reply(n).map(|r| r.0.clone()),
            ["Responses", n, "Icon"] => reply(n).map(|r| r.1.to_string()),
            ["ResponsesReady"] => Some(u8::from(c.is_some_and(|c| c.ready)).to_string()),
            ["HasVO"] => Some(u8::from(c.is_some_and(|c| c.has_voice)).to_string()),
            _ => None,
        }
    }

    /// A path below `Cutscene`: what a script's cutscene says now.
    pub(crate) fn cutscene_path(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["SubtitleText"] => Some(self.subtitle.clone()),
            _ => None,
        }
    }

    /// How many replies the conversation offers, none for another path.
    pub(crate) fn conversation_count(&self, path: &str) -> Option<usize> {
        (path == "Conversation.Responses").then(|| self.conversation.as_ref().map_or(0, |c| c.responses.len()))
    }
}
