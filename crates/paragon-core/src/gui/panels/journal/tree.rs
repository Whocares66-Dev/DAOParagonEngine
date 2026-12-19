use super::super::openers::{flag, index, with_parts};
use crate::gui::tree::Tree;
use crate::gui::views::QuestView;
use crate::world::plots::journal::{Journal, JournalEntry, TalkText};
use crate::world::state::object::TlkString;

/// The text of one of the journal's `LocString`s, kept as its string id (none where it has none) and its own text
/// ("" for none): [`TlkString::get_text`]'s. A string with a text of its own is a literal (a save's, read whole by
/// `TlkString::ReadFromStruct` 0x0062ED60, which sets it resolved through `LocString::SetText` 0x004D1BB0), shown as
/// it is whatever its id; else the id's text in the talk table, `string` (empty for an id no table has); empty with
/// neither.
fn loc_text(strref: Option<u32>, own: &str, string: TalkText) -> String {
    TlkString {
        // The exe's dword, as the object's name keeps it: the id of none (0xFFFFFFFF) is -1.
        strref: strref.map(|id| id as i32),
        text: (!own.is_empty()).then(|| own.to_owned()),
    }
    .get_text(|id| Some(string(id)))
}

/// A quest as the journal's movie reads it (`Journal.PlotList.<n>.*`, `CompletedPlots` and `ActivePlot` alike): the
/// entry's nine attributes (`JournalEntry::JournalEntry` 0x006EBD60 names them). `Name` and `Description` are the
/// texts of the entry's two `LocString`s ([`loc_text`]): a save's own text is shown where the entry holds one, not
/// its string id's. A name left with no text is the plot's resref, the literal `SetPlotFlag` (0x0075F7E0) gives the
/// name of every entry it files for a plot whose name has no text (`name.SetText(resref)`, 0x0075FE83..0x0075FEAC),
/// and the name [`Journal::complete_plot`] answers.
pub fn quest_view(entry: &JournalEntry, string: TalkText) -> QuestView {
    let name = loc_text(entry.title, &entry.title_string, string);
    QuestView {
        resref: entry.resref.clone(),
        parent: entry.parent.clone(),
        group: entry.group.clone(),
        name: if name.is_empty() { entry.resref.clone() } else { name },
        description: loc_text(entry.text, &entry.text_string, string),
        completed: entry.completed,
        updated: entry.updated,
        area: entry.area.clone(),
        offer_id: entry.offer_id.clone(),
    }
}

/// The journal's story text as its two readers show it: a save's record of the story (`SaveGame::WriteMetadata`
/// 0x00648110 writes `storyText.GetText()`) and the loading screen's `LoadingText`, which `Journal::ReadFromSave`
/// (0x006F7290) hands the whole string as it ends. The `LocString` at +0x1A4 read by [`loc_text`]: a save's own text
/// where the journal holds one, else its string id's, empty where no story was set.
pub fn story_text(journal: &Journal, string: TalkText) -> String {
    loc_text(Some(journal.story_text), &journal.story_text_string, string)
}

/// The journal's lists as its movie reads them below the root `Journal` (the party's journal, `CJournal`): the quests
/// active and completed, their groups, the codex, and the conversation history. A list's own text is empty; it tells
/// its observers when its members change (lists.rs).
impl Tree {
    /// A path below `Journal`, but the Chanter's board (chanters.rs) and the area map's pins (map.rs).
    pub(crate) fn journal_path(&self, rest: &[&str]) -> Option<String> {
        let j = &self.journal;
        let list = |name: &str| match name {
            "PlotList" => Some(&j.plots),
            "CompletedPlots" => Some(&j.completed),
            _ => None,
        };
        match rest {
            ["PlotList" | "CompletedPlots" | "CodexGroups" | "Conversations"] => Some(String::new()),
            [name @ ("PlotList" | "CompletedPlots"), n, tail @ ..] => list(name)?.get(index(n)?)?.field(tail),
            ["PlotGroups", n, tail @ ..] => {
                let g = j.groups.get(index(n)?)?;
                match tail {
                    ["ResRef"] => Some(g.resref.clone()),
                    ["Name"] => Some(g.name.clone()),
                    ["Priority"] => Some(g.priority.to_string()),
                    ["ExpandedInCurrentQuests"] => Some(flag(g.expanded_in_current)),
                    ["ExpandedInCompletedQuests"] => Some(flag(g.expanded_in_completed)),
                    _ => None,
                }
            }
            ["ActivePlot", tail @ ..] => j.plots.iter().find(|q| q.resref == j.active)?.field(tail),
            ["CodexUpdated"] => Some(flag(j.codex.iter().flat_map(|g| &g.entries).any(|e| e.updated))),
            ["CodexGroups", n, tail @ ..] => {
                let g = j.codex.get(index(n)?)?;
                match tail {
                    ["CodexGroup"] => Some(g.group.to_string()),
                    ["Name"] => Some(g.name.clone()),
                    ["Updated"] => Some(flag(g.entries.iter().any(|e| e.updated))),
                    ["CodexList", m, rest @ ..] => {
                        let e = g.entries.get(index(m)?)?;
                        match rest {
                            ["ResRef"] => Some(e.resref.clone()),
                            ["Name"] => Some(e.name.clone()),
                            ["Locked"] => Some(flag(e.locked)),
                            ["Updated"] => Some(flag(e.updated)),
                            ["Index"] => Some(e.index.to_string()),
                            ["Descriptions", k] => e.descriptions.get(index(k)?).cloned(),
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }
            // The conversation history (the journal's `Conversations`, +0x188, newest first; DAOLib dev/PLOTS.md, "The
            // conversation history"). Each line's `Speaker` and `Line` are unsigned int attributes holding string ids
            // and `Player` a bool (`ConversationLine::ConversationLine` 0x006ECFE0), which the movie reads as they are
            // and turns into text itself.
            ["Conversations", n, "ConversationLines", m, field] => {
                let record = j.conversations.get(index(n)?)?;
                let [speaker, line, player] = *record.get(index(m)?)?;
                match *field {
                    "Speaker" => Some(speaker.to_string()),
                    "Line" => Some(line.to_string()),
                    "Player" => Some(flag(player != 0)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// How many members a list below `Journal` holds, none for another path.
    pub(crate) fn journal_count(&self, rest: &str) -> Option<usize> {
        let j = &self.journal;
        with_parts(rest, |parts| {
            Some(match parts {
                ["PlotList"] => j.plots.len(),
                ["CompletedPlots"] => j.completed.len(),
                ["PlotGroups"] => j.groups.len(),
                ["CodexGroups"] => j.codex.len(),
                ["CodexGroups", n, "CodexList"] => index(n).and_then(|n| j.codex.get(n)).map_or(0, |g| g.entries.len()),
                ["CodexGroups", n, "CodexList", m, "Descriptions"] => index(n)
                    .and_then(|n| j.codex.get(n))
                    .zip(index(m))
                    .and_then(|(g, m)| g.entries.get(m))
                    .map_or(0, |e| e.descriptions.len()),
                ["Conversations"] => j.conversations.len(),
                ["Conversations", n, "ConversationLines"] => {
                    index(n).and_then(|n| j.conversations.get(n)).map_or(0, Vec::len)
                }
                _ => return None,
            })
        })
    }
}

/// The movie's writes of a quest group's two Expanded flags (`Journal.PlotGroups.<n>.ExpandedInCurrentQuests` and
/// `.ExpandedInCompletedQuests`, written as the player opens or closes the group in either list) kept on the journal's
/// n-th group, whose attributes they are (a save writes them, `Journal::WriteToSave` 0x006ED770), and on the screen's
/// view of it at once: "true" or "1" is open, any other text closed. Each write is taken out of the tree; one past the
/// journal's groups is left. True where a group took one.
pub fn take_group_writes(tree: &mut Tree, journal: &mut Journal) -> bool {
    if tree.written.is_empty() || journal.groups.is_empty() {
        return false;
    }
    let before = tree.written.len();
    tree.written.retain(|path, value| {
        let Some((n, member)) = group_write_path(path) else {
            return true;
        };
        let Some(group) = journal.groups.get_mut(n) else {
            return true;
        };
        let open = matches!(value.as_str(), "true" | "1");
        let view = tree.journal.groups.get_mut(n);
        let (kept, shown) = match member {
            "ExpandedInCurrentQuests" => (&mut group.open_in_current, view.map(|v| &mut v.expanded_in_current)),
            "ExpandedInCompletedQuests" => (&mut group.open_in_completed, view.map(|v| &mut v.expanded_in_completed)),
            _ => return true,
        };
        *kept = open;
        if let Some(shown) = shown {
            *shown = open;
        }
        false
    });
    tree.written.len() != before
}

fn group_write_path(path: &str) -> Option<(usize, &str)> {
    let (n, member) = path.strip_prefix("Journal.PlotGroups.")?.split_once('.')?;
    // The movie's indexed attribute has an unsigned decimal index with no leading zeroes.
    match n.as_bytes() {
        [b'0'] | [b'1'..=b'9', ..] => Some((index(n)?, member)),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
