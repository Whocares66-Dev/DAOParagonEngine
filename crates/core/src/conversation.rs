//! A conversation's rules, as the exe's `Conversation` object decides them (DAOLib dev/PLOTS.md, CONVERSATIONS reading, and the
//! reconciled readings of #355 and #361): which lines may be offered, what a line's condition and action do, the order the
//! replies are offered in, and the line a reply leads to. No engine in it: the line data is reached through [`Line`] and
//! [`Check`] (the app's lines implement them over the file's), the scripts and plots through [`Scripts`], the world is the
//! core's.
//!
//! The app (crates/paragon/src/conversation/dialogue.rs) keeps the mode's own state (`Playing`), the camera, the voice and the
//! journal; its `Runner`, `run_action`, `visible`, `spoken`, `first_holding`, `advance`, `switch` and `passed_over` are these
//! functions and should call them (the wiring is in the batch report).

// Ledger: the exe functions ported or covered by this module, by address (the doc comments cite them where they are used).
// 0x0068d840 Conversation::GetLine
// 0x007eed30 Conversation::BeginOnce
// 0x007ef150 Conversation::HasConvHeader
// 0x007ef310 Conversation::Open
// 0x007ef5b0 ConversationFile::LineChildCount
// 0x007ef610 ConversationFile::LineChildren
// 0x007ef660 Conversation::IsLineAmbient
// 0x007ef6b0 ConversationFile::LineCondPlotGuid
// 0x007ef740 ConversationFile::LineCondPlotFlag
// 0x007ef7d0 ConversationFile::LineCondPlotTest
// 0x007ef850 Conversation::GetLineConditionScript
// 0x007ef8e0 Conversation::GetLineConditionScriptParameter
// 0x007ef970 Conversation::GetLineActionPlotGuid
// 0x007efa00 Conversation::GetLineActionPlotFlag
// 0x007efa90 Conversation::GetLineActionPlotTest
// 0x007efb10 Conversation::GetLineActionScript
// 0x007efba0 Conversation::GetLineActionScriptParameter
// 0x007efc30 Conversation::LineHasCut
// 0x007efc70 Conversation::IsLineSkip
// 0x007efe90 Conversation::GetLineActiveCount
// 0x007efef0 Conversation::GetLineActiveKeyTag
// 0x007eff80 Conversation::GetLineActiveValueTag
// 0x007f03d0 Conversation::GetLineSpeakerTag
// 0x007f14d0 Conversation::FirstAvailableStart
// 0x007f26f0 Conversation::SendAmbientContinue
// 0x0068ccf0 GameModeDialog::IsPointInBounds
// 0x0068f820 GameModeDialog::AddKeptCreature
// 0x0068d260 ConversationData::HandleMessage_SelectResponseMessage
// 0x006fe8a0 CAmbientDialogManager::ResetEntryTimers
// 0x006fe900 CAmbientDialogManager::WriteToSave
// 0x006fed90 CAmbientDialogManager::ReadFromSave
// 0x007eed70 Conversation::LeaveDialogueMode
// 0x007f02f0 Conversation::LineListener
// 0x0068d050 GameModeDialog::HandleMessage_SelectResponseMessage
// 0x0068f470 GameModeDialog::AbortConversation

use crate::world::{ConversationGlobals, World};
use std::collections::HashSet;

/// A condition or an action of a line (core's `PlotCheck`): a plot's flag tested or set, and a script with a parameter.
pub trait Check {
    /// The plot's GUID; empty for none.
    fn plot(&self) -> &str;
    /// The plot's flag; -1 for none.
    fn flag(&self) -> i32;
    /// The value the flag is tested against, or set to (non-zero true).
    fn test(&self) -> u8;
    /// The script; empty for none.
    fn script(&self) -> &str;
    /// The script's parameter (`GetConversationEntryParameter`).
    fn parameter(&self) -> i32;
}

/// A line of a conversation (core's `ConversationLine`), the fields the rules read.
pub trait Line {
    type Check: Check;
    /// Whether the player says it (a reply), else the NPC.
    fn is_player(&self) -> bool;
    /// The text's string reference.
    fn text(&self) -> u32;
    /// ConversationLineAmbient (12207).
    fn ambient(&self) -> bool;
    /// Visibility (12206): 0 always, 1 once in a conversation, 2 once in a game.
    fn visibility(&self) -> i32;
    fn condition(&self) -> &Self::Check;
    fn action(&self) -> &Self::Check;
    fn children(&self) -> &[u32];
    fn fast_path(&self) -> bool;
    fn skip(&self) -> bool;
    /// Whether it plays a cutscene.
    fn has_cutscene(&self) -> bool;
    /// ConversationLineActive: each tag and when (1 activate at its start, 2 after it, 3 deactivate at its start, 4 after it).
    fn switches(&self) -> &[(String, i32)];
}

/// What a line's script and plot do: the script machine and the plots (the plot's own script called), the install's or a test's.
pub trait Scripts {
    /// A script run at once for `owner` (OBJECT_SELF): the int it returns, if it returns one; an error where RunScript
    /// (0x00A31E70) answers 0 (no such script, the run aborted).
    fn run(&mut self, world: &mut World, name: &str, owner: u32) -> Result<Option<i32>, String>;
    /// A plot's flag as the engine reads it (`GetPlotFlag`).
    fn plot_flag(&mut self, world: &mut World, plot: &str, flag: i32, owner: u32) -> bool;
    /// A plot's flag set as the engine sets it (`SetPlotFlag` 0x0075F7E0).
    fn set_plot_flag(&mut self, world: &mut World, plot: &str, flag: i32, value: bool, owner: u32);
}

/// `IsLineAvailable` fails once this many lines were passed over in a row (`Conversation` +0x90, 0x007F0D30).
pub const PASS_LIMIT: u32 = 1000;
/// The most replies a line offers (`ShowResponses` 0x00690B70).
pub const MAX_REPLIES: usize = 6;

/// The line's script condition (`RunLineConditionScript` 0x007F0420; the script must run, answer an int and not 0). It first
/// sets the client app's +0x210 to the condition's parameter and +0x214 to the line's own ConversationLineAmbient, whether or
/// not it has a script (stores at 0x007F0486 and 0x007F04CA). No script is true. A script that cannot be run is false.
pub fn script_holds<L: Line>(world: &mut World, scripts: &mut dyn Scripts, owner: u32, l: &L) -> bool {
    let check = l.condition();
    world.conversation_globals = ConversationGlobals {
        parameter: check.parameter(),
        ambient: l.ambient(),
    };
    if check.script().is_empty() {
        return true;
    }
    matches!(scripts.run(world, check.script(), owner), Ok(Some(answer)) if answer != 0)
}

/// The line's plot condition (`PlotConditionHolds` 0x007EF090; the plot, flag and test read by 0x007EF610..0x007EF7D0): no plot
/// is true, else the flag's value (the plot's script called, as the engine's GetPlotFlag does) is the test.
pub fn plot_holds<L: Line>(world: &mut World, scripts: &mut dyn Scripts, owner: u32, l: &L) -> bool {
    let check = l.condition();
    if check.plot().is_empty() || check.flag() < 0 {
        return true;
    }
    let set = scripts.plot_flag(world, check.plot(), check.flag(), owner);
    set == (check.test() != 0)
}

/// Whether a line's Visibility lets it be offered: not yet spoken in this conversation (1: `once`, by index), or in this game
/// (2: the world's `lines_spoken`, by text; 0x007F05B0, 0x007F0C80).
pub fn visible<L: Line>(world: &World, once: &HashSet<u32>, i: u32, l: &L) -> bool {
    match l.visibility() {
        1 => !once.contains(&i),
        2 => !world.lines_spoken.contains(&l.text()),
        _ => true,
    }
}

/// A line spoken, kept if its Visibility shows it once (`PlayLine` 0x007F1640 for 1, 0x007F1700 for 2).
pub fn spoken<L: Line>(world: &mut World, once: &mut HashSet<u32>, i: u32, l: &L) {
    match l.visibility() {
        1 => _ = once.insert(i),
        2 => _ = world.lines_spoken.insert(l.text()),
        _ => {}
    }
}

/// `IsLineAvailable` (0x007F0D30): the script condition, the plot condition, not seen in the game for Visibility 2, not used in
/// this conversation for Visibility 1 and fewer than [`PASS_LIMIT`] lines passed over in a row (`passed`), all evaluated and
/// ANDed with `&`, none skipped: a failed script still has its plot condition asked, and its plot script run.
pub fn is_available<L: Line>(
    world: &mut World,
    scripts: &mut dyn Scripts,
    owner: u32,
    once: &HashSet<u32>,
    passed: u32,
    i: u32,
    l: &L,
) -> bool {
    let script = script_holds(world, scripts, owner, l);
    let plot = plot_holds(world, scripts, owner, l);
    let unseen = visible(world, once, i, l);
    script & plot & unseen & (passed < PASS_LIMIT)
}

/// A conversation's action (`RunAction` 0x007EEDC0: a line's, a reply's through 0x007F0560, the end's through `~Conversation`),
/// in its order: the client app's +0x210 = the action's parameter (0x007EEDF1), +0x214 = the conversation's ambient flag
/// (+0x35, 0x007EEE00), neither restored after; its script, if it names one, run with the conversation's owner as OBJECT_SELF
/// (0x007EEE1C..0x007EEE3E); then, whatever the script did, a plot named has its flag set to the test (0x007EEE59, `setnz` at
/// 0x007EEE96): the test is the value written, not a condition. It answers whether the script could be run (RunScript's 1
/// after a balanced run, 0 for a missing script or an aborted run, 0x00A31E70), not what the script returned. A flag of -1 is
/// not passed to SetPlotFlag, which finds no such flag and leaves (0x00760203; INFERRED, #169, that -1 is never a flag).
pub fn run_action(world: &mut World, scripts: &mut dyn Scripts, owner: u32, check: &impl Check, ambient: bool) -> bool {
    world.conversation_globals = ConversationGlobals {
        parameter: check.parameter(),
        ambient,
    };
    let ran = check.script().is_empty() || scripts.run(world, check.script(), owner).is_ok();
    if !check.plot().is_empty() && check.flag() >= 0 {
        scripts.set_plot_flag(world, check.plot(), check.flag(), check.test() != 0, owner);
    }
    ran
}

/// A line's switches of one time (its start, or after it): each object of the tag, inactive ones included, activated or
/// deactivated (`LineActive` readers 0x007EFE90..0x007EFF80; ConversationLineActive, DAOLib #178).
pub fn switch<L: Line>(world: &mut World, l: &L, at_start: bool) {
    for (tag, value) in l.switches() {
        let (activate, start) = match value {
            1 => (true, true),
            2 => (true, false),
            3 => (false, true),
            4 => (false, false),
            _ => continue,
        };
        if start != at_start || tag.is_empty() {
            continue;
        }
        if let Some(o) = world.by_tag(tag, 0).and_then(|id| world.get_mut(id)) {
            o.active = activate;
        }
    }
}

/// The line at an index (`Conversation::GetLine` 0x0068D840: none past the list or for an index the file does not hold).
pub fn line_at<L>(lines: &[Option<L>], i: u32) -> Option<&L> {
    lines.get(i as usize).and_then(Option::as_ref)
}

/// The first of `candidates` of the kind wanted (a reply or an NPC line) that may be offered and whose condition holds
/// (`FirstAvailable` 0x007F1100 over a children list, `FirstAvailableStart` 0x007F14D0 over the starting list 12000: it gathers
/// the list's indices and calls the same). The conditions are run in the list's order up to the first that holds.
#[allow(clippy::too_many_arguments)]
pub fn first_available<L: Line>(
    world: &mut World,
    scripts: &mut dyn Scripts,
    owner: u32,
    lines: &[Option<L>],
    candidates: &[u32],
    player: bool,
    once: &HashSet<u32>,
    passed: u32,
) -> Option<u32> {
    candidates.iter().copied().find(|&i| {
        line_at(lines, i)
            .is_some_and(|l| l.is_player() == player && is_available(world, scripts, owner, once, passed, i, l))
    })
}

/// `Conversation::Advance` (0x007F1910) from the NPC line `cur`, by the reply taken or none: the NPC line it plays next, or
/// none where it answers false (the caller ends the conversation):
/// 1. `cur`'s switches after it (0x007F0620(cur, 1) at 0x007F1939);
/// 2. no reply, not ambient: `cur`'s own NPC children are searched (0x007F197E), no reply acted; no reply, ambient: its
///    first available reply child (`FirstAvailableReply` 0x007F11F0) taken, none answering false, and Advance starts again
///    (0x007F1974) with `cur` unchanged, so its switches after it apply twice;
/// 3. a reply: recorded as spoken (Visibility 2 then 1, 0x007F1700, 0x007F1640), then its action; one that cannot be run
///    answers false at once (0x007F199D), what was recorded staying recorded;
/// 4. the first available NPC child of the reply (`FirstAvailable` at 0x007F19B9), which the caller plays.
///
/// The reply's own switches, at its start and after it, are earlier readings of the replies' phases; the after ones run even
/// where the action fails (INFERRED, #169).
#[allow(clippy::too_many_arguments)]
pub fn advance<L: Line>(
    world: &mut World,
    scripts: &mut dyn Scripts,
    owner: u32,
    lines: &[Option<L>],
    once: &mut HashSet<u32>,
    passed: u32,
    cur: u32,
    reply: Option<u32>,
    ambient: bool,
) -> Option<u32> {
    let left = line_at(lines, cur)?;
    switch(world, left, false);
    let reply = match reply {
        Some(reply) => reply,
        None if !ambient => {
            return first_available(world, scripts, owner, lines, left.children(), false, once, passed);
        }
        None => {
            let reply = first_available(world, scripts, owner, lines, left.children(), true, once, passed)?;
            switch(world, left, false);
            reply
        }
    };
    let r = line_at(lines, reply)?;
    switch(world, r, true);
    spoken(world, once, reply, r);
    let ran = run_action(world, scripts, owner, r.action(), ambient);
    switch(world, r, false);
    if !ran {
        return None;
    }
    first_available(world, scripts, owner, lines, r.children(), false, once, passed)
}

/// Whether an NPC line is passed over (not shown, but spoken and its action done): its skip set, or no text and no cutscene;
/// an ambient line on no text alone (DAOLib's reading of `IsLineSkip` 0x007EFC70 with the text test of `PlayLine`).
pub fn passed_over<L: Line>(text_empty: bool, l: &L) -> bool {
    !l.is_player()
        && if l.ambient() {
            text_empty
        } else {
            l.skip() || (text_empty && !l.has_cutscene())
        }
}

/// The replies a line offers, from the available ones in the file's order (`OfferReplies` 0x007F1A40, `ShowResponses`
/// 0x00690B70): those with text, the empty "continue" only where none has; the first with FastPath moved to the top, the rest
/// in the file's order; [`MAX_REPLIES`] at most. `reply` gives each index's (has text, fast path).
pub fn offered_replies(available: &[u32], reply: impl Fn(u32) -> (bool, bool)) -> Vec<u32> {
    let mut offered = available.to_vec();
    if offered.iter().any(|&i| reply(i).0) {
        offered.retain(|&i| reply(i).0);
    }
    if let Some(at) = offered.iter().position(|&i| reply(i).1) {
        let fast = offered.remove(at);
        offered.insert(0, fast);
    }
    offered.truncate(MAX_REPLIES);
    offered
}

/// How near the hero must be to a bark's speaker for its line to show (and its voice to play): 35.0 (0x00B1524C, Arm 0x006FF190).
pub const BARK_RANGE: f32 = 35.0;
/// A bark's priority in the ambient manager (entry +0x18, a double): where it comes from is not read, so all are equal
/// (INFERRED, #169), a bark playing for its speaker then refusing another's.
pub const BARK_PRIORITY: f64 = 0.0;

/// What the ambient manager answers a line's request (`CAmbientDialogManager::RequestLine` 0x006FFAA0, which answers true or
/// false; the admission 0x006FF190).
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    /// False: `PlayLine` fails (0x007F209E).
    Refused,
    /// True, the entry not armed (0x006FF3CD): the speaker is missing, in another area or beyond 35 m, and the bark is never
    /// played.
    Silent,
    /// True, armed, played once loaded (0x006FFAE4, or `Update` 0x006FF570 later).
    Plays,
}

/// The admission (0x006FF190): refused while the speaker is in the running conversation (game mode 4 and 0x0068CC30; the
/// reading is [I] there); refused where an active bark of the same speaker has a priority at least ours, else it is stopped
/// (0x006FF020; the indexes into `active` returned, ascending). Then silent unless `near` ([`near_hero`]). The reading's "same
/// speaker or 0x007F0930 matches" is taken as the same speaker alone (INFERRED, #169: 0x007F0930 is not read).
pub fn request_line(
    in_conversation: bool,
    speaker: u32,
    priority: f64,
    active: &[(u32, f64)],
    near: bool,
) -> (Request, Vec<usize>) {
    if in_conversation {
        return (Request::Refused, Vec::new());
    }
    let mut stopped = Vec::new();
    for (i, &(other, theirs)) in active.iter().enumerate() {
        if other != speaker {
            continue;
        }
        if theirs >= priority {
            return (Request::Refused, Vec::new());
        }
        stopped.push(i);
    }
    (if near { Request::Plays } else { Request::Silent }, stopped)
}

/// Whether the hero is within a bark's range of its speaker, in its area (0x006FF3CD: the controlled creature's, taken as the
/// hero, INFERRED, #169).
pub fn near_hero(world: &World, speaker: u32) -> bool {
    match (world.get(speaker), world.get(world.hero())) {
        (Some(s), Some(h)) => {
            let d = [
                s.position[0] - h.position[0],
                s.position[1] - h.position[1],
                s.position[2] - h.position[2],
            ];
            s.area == h.area && (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= BARK_RANGE
        }
        _ => false,
    }
}

/// The object who speaks a line, from its speaker tag (`Conversation::LineSpeaker` 0x007F0210 through the resolver 0x007F2D80):
/// the owner for OWNER or none, the party's leader for PLAYER (the party's +0x1E8, so the city gates' reserve answers for the
/// hero they stand in for, #297), else the tag's first active object (the speaker lookup passes includeInactive 0, 0x007F0289);
/// one with none falls back to the owner.
pub fn speaker_of(world: &World, owner: u32, tag: &str) -> u32 {
    if tag.is_empty() || tag.eq_ignore_ascii_case("OWNER") {
        owner
    } else if tag.eq_ignore_ascii_case("PLAYER") {
        crate::leader(world)
    } else {
        world
            .tagged(tag)
            .into_iter()
            .find(|&id| world.get(id).is_some_and(|o| o.active))
            .unwrap_or(owner)
    }
}

/// The number of the ambient-continue event (`CScriptEvent` 0x402, EVENT_TYPE_AMBIENT_CONTINUE).
pub const AMBIENT_CONTINUE: i32 = 1026;

/// `Conversation::SendAmbientContinue` (0x007F26F0): the creature is told its ambient behaviour may go on, event 0x402 with
/// itself as target, creator and object 0, at the end of a conversation or a staged scene (`ReleaseLookAt` 0x007F2800). The
/// exe delivers it at once (`AIMaster::DeliverNow`, 0x007F2764) and then calls the creature's vtable slot 0x15C (a creature
/// without ENABLED is put back on pause, DAOLib AI.md); here it is queued for the world's now, which the next drain delivers.
pub fn send_ambient_continue(world: &mut World, creature: u32) {
    if creature == crate::OBJECT_INVALID {
        return;
    }
    let mut e = crate::EventData::new(AMBIENT_CONTINUE);
    e.target = creature;
    e.creator = creature;
    e.objects = vec![creature];
    let at = world.now;
    world.queue(crate::Queued {
        at,
        event: e,
        script: None,
    });
}

/// `Conversation::HasConvHeader` (0x007EF150): a `.dlg`'s bytes are a conversation when they are longer than 0x1C and begin
/// `GFF `, `V4.0`, then (at 12 and 16) `CONV`, `V0.1`.
pub fn has_conv_header(data: &[u8]) -> bool {
    data.len() > 0x1C
        && &data[0..4] == b"GFF "
        && &data[4..8] == b"V4.0"
        && &data[12..16] == b"CONV"
        && &data[16..20] == b"V0.1"
}

/// The resource a conversation opens (`Conversation::Open` 0x007EF310): the name as given, with `.dlg` appended where it holds
/// none (a search for ".dlg" anywhere in it, case-sensitive); none for an empty name.
pub fn dlg_resource_name(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    Some(if name.contains(".dlg") {
        name.to_string()
    } else {
        format!("{name}.dlg")
    })
}

/// `Conversation::BeginOnce` (0x007EED30): dialogue mode is begun once per conversation (+0x34 set), and only while the client
/// has a mode controller (`g_clientExoApp` +0xD0). Answers whether it is to be begun now.
pub fn begin_once(entered: &mut bool, has_controller: bool) -> bool {
    if !*entered && has_controller {
        *entered = true;
        return true;
    }
    false
}

/// `Conversation::LineListener` (0x007F02F0): the line's listener tag resolved against the conversation's owner (the resolver,
/// 0x007F2D80, `speaker_of`'s sibling); an unresolved one (-1) is the conversation's other party (+0x2C).
pub fn listener_of(resolved: Option<u32>, other: u32) -> u32 {
    resolved.unwrap_or(other)
}

/// What `Conversation::LeaveDialogueMode` (0x007EED70) does: with `end` the mode's `EndConversation` (0x0068F640, which hands the
/// conversation on without deleting it); otherwise, if dialogue mode was entered (+0x34) the mode is aborted
/// (`AbortConversation` 0x0068F470: the cut player torn down, the conversation's creature's effects resumed, the state reset,
/// the conversation marked finished) and the entered flag cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveMode {
    End,
    Abort,
    Nothing,
}

pub fn leave_dialogue_mode(entered: &mut bool, end: bool) -> LeaveMode {
    if end {
        LeaveMode::End
    } else if std::mem::take(entered) {
        LeaveMode::Abort
    } else {
        LeaveMode::Nothing
    }
}

/// `GameModeDialog::HandleMessage_SelectResponseMessage` (0x0068D050): whether a reply chosen by the GUI (index `idx` of the offered
/// ones) is queued (`QueueReply`). Ignored once the mode is finished (+0x2BC) or while the skip lockout (+0x258) runs. A reply
/// offered with no text (or no line) is not taken this way unless the cut flag (+0x1B4) is set: its "continue" is taken by skip or
/// by itself. `offered[i]` is the reply's text state (none for a slot of -1, else whether it has text); an index past them is
/// handed to `QueueReply`, which refuses it.
pub fn select_response(finished: bool, lockout: f32, cut_flag: bool, offered: &[Option<bool>], idx: usize) -> bool {
    if finished || lockout > 0.0 {
        return false;
    }
    let blocked = idx < offered.len() && !cut_flag && !offered[idx].unwrap_or(false);
    !blocked
}

// ---- The ambient dialogue manager's saved barks, its timers and its update (CAmbientDialogManager).

/// The save list of live barks (`SavegameAmbientDialog*`, 16530) and its fields: the owner, the speaker, the conversation's name
/// and the strref of the line it is at (0x006FE900, 0x006FED90).
pub const SAVE_AMBIENT_LIST: u32 = 0x4092;
pub const SAVE_AMBIENT_OWNER: u32 = 0x4093;
pub const SAVE_AMBIENT_SPEAKER: u32 = 0x4094;
pub const SAVE_AMBIENT_CONVERSATION: u32 = 0x4095;
pub const SAVE_AMBIENT_LINE: u32 = 0x4096;

/// A bark's entry in the manager (`AmbientDialogEntry`, 0x38 bytes, 0x006FE200): its owner (+0), speaker (+4), conversation's name,
/// the conversation's current line's text strref, its timer (+0x10) and whether it waits to load (+0x2C, INFERRED) and whether the
/// speaker reverts its animation when the line ends (+0x24).
#[derive(Clone, Debug, PartialEq)]
pub struct BarkEntry {
    pub owner: u32,
    pub speaker: u32,
    pub conversation: String,
    pub line_text: u32,
    pub timer: f32,
    pub pending: bool,
    pub revert_animation: bool,
}

/// One saved bark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarkSave {
    pub owner: u32,
    pub speaker: u32,
    pub conversation: String,
    pub line_text: u32,
}

/// `CAmbientDialogManager::WriteToSave` (0x006FE900): the list resized to the manager's entry count, each entry (those that exist)
/// written in order with its owner, speaker, the conversation's name and its current line's text strref. The save writer puts
/// each under [`SAVE_AMBIENT_LIST`]'s fields.
pub fn write_barks(entries: &[BarkEntry]) -> Vec<BarkSave> {
    entries
        .iter()
        .map(|e| BarkSave {
            owner: e.owner,
            speaker: e.speaker,
            conversation: e.conversation.clone(),
            line_text: e.line_text,
        })
        .collect()
}

/// `CAmbientDialogManager::ReadFromSave` (0x006FED90) keeps each saved element as a queued re-creation (+0x34). The manager's
/// update then takes them with `SwapRemoveAt(0)`: the first, then the last moved into its place, and so on. The order the
/// queue of `n` is taken in, by position in the saved list.
pub fn restore_order(n: usize) -> Vec<usize> {
    let mut queue: Vec<usize> = (0..n).collect();
    let mut order = Vec::with_capacity(n);
    while !queue.is_empty() {
        order.push(queue.swap_remove(0));
    }
    order
}

/// What a bark restored from a save does (`CAmbientDialogManager::Update` 0x006FF570): the conversation of that name is opened
/// with the saved owner and speaker, its start strref set to the saved line's text, then `Start` and `PlayStartLine`.
pub fn restored_start(save: &BarkSave) -> (u32, u32, Option<String>, u32) {
    (
        save.owner,
        save.speaker,
        crate::conversation::dlg_resource_name(&save.conversation),
        save.line_text,
    )
}

/// The manager's per-frame state (`CAmbientDialogManager::Update` 0x006FF570, flag at +0): while the game is not running (paused,
/// or the mode that decides ambient dialogue is not on; the second test is vtable slot 0x54 of the object at app +0x114's +0x74,
/// INFERRED) the first such update sets every entry's timer to 0 (`ResetEntryTimers` 0x006FE8A0) and the flag; a running update
/// clears the flag and runs the entries.
#[derive(Clone, Copy, Debug, Default)]
pub struct AmbientManager {
    pub paused: bool,
}

impl AmbientManager {
    /// Answers whether the entries are to run this frame. Not running: the timers are zeroed once, on the first update.
    pub fn update(&mut self, running: bool, timers: &mut [f32]) -> bool {
        if running {
            self.paused = false;
            return true;
        }
        if !self.paused {
            timers.iter_mut().for_each(|t| *t = 0.0);
        }
        self.paused = true;
        false
    }
}

/// What a running entry does in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarkTick {
    /// Nothing yet.
    Wait,
    /// The entry was waiting and is ready: `PlayLine` is made (an end of the entry where it fails).
    PlayLine,
    /// The line is over: its floaty removed, the speaker's animation reverted if the entry says so (a blend of 1.0 over -2.0, once),
    /// then `Conversation::Advance(-1)`; the entry ends where that answers false.
    Advance { revert: bool },
}

/// One frame of an entry (0x006FF570's loop). A waiting entry plays its line once `IsReady`. A playing one takes `dt` off its
/// timer; at 0 or below, if the speaker has a voice (`speaker_voice` is `Some(finished)`) that is not finished, it waits on; else
/// the line is over.
pub fn bark_tick(e: &mut BarkEntry, dt: f32, ready: bool, speaker_voice: Option<bool>) -> BarkTick {
    if e.pending {
        return if ready { BarkTick::PlayLine } else { BarkTick::Wait };
    }
    e.timer -= dt;
    if e.timer > 0.0 || speaker_voice == Some(false) {
        return BarkTick::Wait;
    }
    BarkTick::Advance {
        revert: e.revert_animation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ObjectType;

    #[derive(Clone, Default)]
    struct C {
        plot: String,
        flag: i32,
        test: u8,
        script: String,
        parameter: i32,
    }
    impl Check for C {
        fn plot(&self) -> &str {
            &self.plot
        }
        fn flag(&self) -> i32 {
            self.flag
        }
        fn test(&self) -> u8 {
            self.test
        }
        fn script(&self) -> &str {
            &self.script
        }
        fn parameter(&self) -> i32 {
            self.parameter
        }
    }

    #[derive(Clone, Default)]
    struct L {
        player: bool,
        text: u32,
        visibility: i32,
        condition: C,
        action: C,
        children: Vec<u32>,
        fast: bool,
        ambient: bool,
        switches: Vec<(String, i32)>,
    }
    impl Line for L {
        type Check = C;
        fn is_player(&self) -> bool {
            self.player
        }
        fn text(&self) -> u32 {
            self.text
        }
        fn ambient(&self) -> bool {
            self.ambient
        }
        fn visibility(&self) -> i32 {
            self.visibility
        }
        fn condition(&self) -> &C {
            &self.condition
        }
        fn action(&self) -> &C {
            &self.action
        }
        fn children(&self) -> &[u32] {
            &self.children
        }
        fn fast_path(&self) -> bool {
            self.fast
        }
        fn skip(&self) -> bool {
            false
        }
        fn has_cutscene(&self) -> bool {
            false
        }
        fn switches(&self) -> &[(String, i32)] {
            &self.switches
        }
    }

    /// Scripts that answer by name and record what ran and which flags were set.
    #[derive(Default)]
    struct Recorder {
        ran: Vec<String>,
        set: Vec<(String, i32, bool)>,
        flags: Vec<(String, i32, bool)>,
    }
    impl Scripts for Recorder {
        fn run(&mut self, _: &mut World, name: &str, _: u32) -> Result<Option<i32>, String> {
            self.ran.push(name.to_string());
            match name {
                "yes" => Ok(Some(1)),
                "no" => Ok(Some(0)),
                _ => Err("no such script".into()),
            }
        }
        fn plot_flag(&mut self, _: &mut World, plot: &str, flag: i32, _: u32) -> bool {
            self.flags.iter().any(|f| f.0 == plot && f.1 == flag && f.2)
        }
        fn set_plot_flag(&mut self, _: &mut World, plot: &str, flag: i32, value: bool, _: u32) {
            self.set.push((plot.to_string(), flag, value));
        }
    }

    fn scripted(script: &str) -> C {
        C {
            script: script.into(),
            flag: -1,
            ..C::default()
        }
    }

    /// A line is offered only if every one of its checks passes, and all of them are asked even after one fails
    /// (`IsLineAvailable` 0x007F0D30 ANDs without short-circuit): a plot condition's script is still run.
    #[test]
    fn a_failed_script_condition_still_asks_the_plot_condition() {
        let mut world = World::default();
        let mut scripts = Recorder::default();
        let l = L {
            condition: C {
                script: "no".into(),
                plot: "p".into(),
                flag: 3,
                test: 1,
                ..C::default()
            },
            ..L::default()
        };
        let ok = is_available(&mut world, &mut scripts, 0, &HashSet::new(), 0, 0, &l);
        assert!(!ok);
        assert_eq!(scripts.ran, ["no"]);
        // The plot was asked too: the same line with its flag set and a passing script is offered.
        scripts.flags.push(("p".into(), 3, true));
        let l = L {
            condition: C {
                script: "yes".into(),
                ..l.condition
            },
            ..L::default()
        };
        assert!(is_available(&mut world, &mut scripts, 0, &HashSet::new(), 0, 0, &l));
        // And a conversation that passed over 1000 lines in a row offers nothing more.
        assert!(!is_available(
            &mut world,
            &mut scripts,
            0,
            &HashSet::new(),
            PASS_LIMIT,
            0,
            &l
        ));
    }

    /// A condition leaves its parameter and its line's ambient flag for the script to read, with or without a script
    /// (stores at 0x007F0486 and 0x007F04CA).
    #[test]
    fn a_condition_leaves_its_globals_even_without_a_script() {
        let mut world = World::default();
        let mut scripts = Recorder::default();
        let l = L {
            ambient: true,
            condition: C {
                parameter: 9,
                flag: -1,
                ..C::default()
            },
            ..L::default()
        };
        assert!(script_holds(&mut world, &mut scripts, 0, &l));
        assert_eq!(
            world.conversation_globals,
            ConversationGlobals {
                parameter: 9,
                ambient: true
            }
        );
    }

    /// An action writes its plot flag whatever the script did (a script that cannot be run still answers false but the flag is
    /// set), and a flag of -1 is never written (RunAction 0x007EEDC0).
    #[test]
    fn an_action_sets_its_flag_even_when_its_script_fails() {
        let mut world = World::default();
        let mut scripts = Recorder::default();
        let failing = C {
            script: "missing".into(),
            plot: "p".into(),
            flag: 2,
            test: 1,
            parameter: 4,
        };
        assert!(!run_action(&mut world, &mut scripts, 0, &failing, true));
        assert_eq!(scripts.set, [("p".to_string(), 2, true)]);
        assert_eq!(world.conversation_globals.parameter, 4);
        let none = C {
            plot: "p".into(),
            flag: -1,
            ..C::default()
        };
        assert!(run_action(&mut world, &mut scripts, 0, &none, false));
        assert_eq!(scripts.set.len(), 1);
    }

    /// A line shown once is not offered again in its conversation (1) or in the game (2).
    #[test]
    fn visibility_hides_a_line_once_spoken() {
        let mut world = World::default();
        let mut once = HashSet::new();
        let (a, b, c) = (
            L {
                visibility: 1,
                ..L::default()
            },
            L {
                visibility: 2,
                text: 77,
                ..L::default()
            },
            L::default(),
        );
        for (i, l) in [&a, &b, &c].into_iter().enumerate() {
            assert!(visible(&world, &once, i as u32, l));
            spoken(&mut world, &mut once, i as u32, l);
        }
        assert!(!visible(&world, &once, 0, &a));
        assert!(!visible(&world, &once, 1, &b));
        assert!(visible(&world, &once, 2, &c));
        // Visibility 2 outlives the conversation: another one's once-set does not matter.
        assert!(!visible(&world, &HashSet::new(), 5, &b));
    }

    fn npc(children: &[u32]) -> L {
        L {
            children: children.into(),
            ..L::default()
        }
    }
    fn reply(children: &[u32]) -> L {
        L {
            player: true,
            text: 1,
            children: children.into(),
            ..L::default()
        }
    }

    /// Taking a reply runs its action, then plays the first available NPC line below it; a reply whose script cannot run ends
    /// the conversation. The first NPC child whose condition fails is passed to the next (`Advance` 0x007F1910).
    #[test]
    fn a_reply_leads_to_the_first_available_npc_line_below_it() {
        let mut world = World::default();
        let mut scripts = Recorder::default();
        let mut blocked = npc(&[]);
        blocked.condition = scripted("no");
        let mut r = reply(&[2, 3]);
        r.action = scripted("yes");
        // 0 the NPC line, 1 the reply, 2 blocked, 3 the line to play.
        let lines = vec![Some(npc(&[1])), Some(r), Some(blocked), Some(npc(&[]))];
        let mut once = HashSet::new();
        let next = advance(&mut world, &mut scripts, 0, &lines, &mut once, 0, 0, Some(1), false);
        assert_eq!(next, Some(3));
        assert_eq!(scripts.ran, ["yes", "no"]);

        let mut bad = reply(&[3]);
        bad.action = scripted("missing");
        let lines = vec![Some(npc(&[1])), Some(bad), None, Some(npc(&[]))];
        assert_eq!(
            advance(&mut world, &mut scripts, 0, &lines, &mut once, 0, 0, Some(1), false),
            None
        );
    }

    /// An ambient line takes its first available reply by itself (no player to choose).
    #[test]
    fn an_ambient_line_takes_its_first_reply_itself() {
        let mut world = World::default();
        let mut scripts = Recorder::default();
        let mut hidden = reply(&[]);
        hidden.condition = scripted("no");
        let lines = vec![Some(npc(&[1, 2])), Some(hidden), Some(reply(&[3])), Some(npc(&[]))];
        let mut once = HashSet::new();
        let next = advance(&mut world, &mut scripts, 0, &lines, &mut once, 0, 0, None, true);
        assert_eq!(next, Some(3));
    }

    /// A line's switches act at their time and reach inactive objects (the line's start or its end).
    #[test]
    fn switches_act_at_their_time() {
        let mut world = World::default();
        let a = world.add(ObjectType::Creature, "guard", "g", 0, [0.0; 3]);
        world.get_mut(a).unwrap().active = false;
        let l = L {
            switches: vec![("guard".into(), 2), ("guard".into(), 3)],
            ..L::default()
        };
        switch(&mut world, &l, false);
        assert!(world.get(a).unwrap().active, "2: activated after the line");
        switch(&mut world, &l, true);
        assert!(!world.get(a).unwrap().active, "3: deactivated at its start");
    }

    /// The replies offered: the worded ones, the empty "continue" only where none has text, the fast path first, six at most.
    #[test]
    fn replies_are_offered_worded_fast_first_and_six_at_most() {
        let info = |i: u32| (i != 0, i == 4);
        assert_eq!(
            offered_replies(&[0, 1, 2], info),
            [1, 2],
            "empty ones go where any has text"
        );
        assert_eq!(offered_replies(&[0], info), [0], "a lone empty reply is the continue");
        assert_eq!(offered_replies(&[1, 2, 4], info), [4, 1, 2], "fast path to the top");
        let many: Vec<u32> = (1..=9).collect();
        assert_eq!(offered_replies(&many, |_| (true, false)).len(), MAX_REPLIES);
    }

    /// A blank NPC line is passed over; a blank one with a cutscene is not; an ambient one goes on its text alone.
    #[test]
    fn a_blank_line_is_passed_over_unless_it_plays_a_cut() {
        let plain = npc(&[]);
        assert!(passed_over(true, &plain));
        assert!(!passed_over(false, &plain));
        assert!(!passed_over(true, &reply(&[])));
        let ambient = L {
            ambient: true,
            ..npc(&[])
        };
        assert!(passed_over(true, &ambient) && !passed_over(false, &ambient));
    }

    /// RequestLine's admission (0x006FF190): refused in the speaker's running conversation or by a bark of its speaker of
    /// equal or higher priority, a lower one stopped; true but silent beyond 35 m or in another area.
    #[test]
    fn a_line_request_is_refused_stopped_or_silent() {
        assert_eq!(request_line(true, 1, 0.0, &[], true).0, Request::Refused);
        assert_eq!(request_line(false, 1, 0.0, &[(1, 0.0)], true).0, Request::Refused);
        assert_eq!(request_line(false, 1, 0.0, &[(1, 1.0)], true).0, Request::Refused);
        assert_eq!(
            request_line(false, 1, 1.0, &[(2, 5.0), (1, 0.0)], true),
            (Request::Plays, vec![1])
        );
        assert_eq!(request_line(false, 1, 0.0, &[(2, 5.0)], true), (Request::Plays, vec![]));
        assert_eq!(request_line(false, 1, 0.0, &[], false), (Request::Silent, vec![]));
    }

    /// A bark shows only within 35 m of the hero in the hero's area (Arm 0x006FF190, jump at 0x006FF3CD).
    #[test]
    fn the_range_of_a_bark_is_35_m_in_the_same_area() {
        let mut world = World::default();
        let module = world.module();
        let hero = world.hero();
        let a = world.add(ObjectType::Area, "a", "a", module, [0.0; 3]);
        let b = world.add(ObjectType::Area, "b", "b", module, [0.0; 3]);
        let mut at = |tag: &str, area: u32, x: f32| world.add(ObjectType::Creature, tag, tag, area, [x, 0.0, 0.0]);
        let (near, far, other) = (at("near", a, 35.0), at("far", a, 35.5), at("other", b, 1.0));
        if let Some(h) = world.get_mut(hero) {
            h.area = a;
            h.position = [0.0; 3];
        }
        assert!(near_hero(&world, near));
        assert!(!near_hero(&world, far));
        assert!(!near_hero(&world, other));
    }

    /// OWNER and no tag are the conversation's owner; a tag is its first active object, the owner when there is none.
    #[test]
    fn a_speaker_is_the_owner_the_leader_or_the_tags_active_object() {
        let mut world = World::default();
        let owner = world.add(ObjectType::Creature, "o", "o", 0, [0.0; 3]);
        let guard = world.add(ObjectType::Creature, "guard", "g", 0, [0.0; 3]);
        assert_eq!(speaker_of(&world, owner, ""), owner);
        assert_eq!(speaker_of(&world, owner, "owner"), owner);
        assert_eq!(speaker_of(&world, owner, "PLAYER"), crate::leader(&world));
        assert_eq!(speaker_of(&world, owner, "guard"), guard);
        world.get_mut(guard).unwrap().active = false;
        assert_eq!(speaker_of(&world, owner, "guard"), owner);
    }

    /// A conversation file is told by its header, its resource named with .dlg, dialogue mode begun once, and the creature told
    /// to go on with its ambient behaviour when it ends.
    #[test]
    fn opening_and_ending_a_conversation() {
        let mut file = b"GFF V4.0\0\0\0\0CONVV0.1".to_vec();
        file.resize(0x20, 0);
        assert!(has_conv_header(&file));
        assert!(!has_conv_header(&file[..0x1C]));
        file[12] = b'X';
        assert!(!has_conv_header(&file));
        assert_eq!(dlg_resource_name("bhm_tower").as_deref(), Some("bhm_tower.dlg"));
        assert_eq!(dlg_resource_name("a.dlg").as_deref(), Some("a.dlg"));
        assert_eq!(dlg_resource_name(""), None);
        let mut entered = false;
        assert!(!begin_once(&mut entered, false));
        assert!(begin_once(&mut entered, true) && !begin_once(&mut entered, true));
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", 0, [0.0; 3]);
        let before = world.queue_len();
        send_ambient_continue(&mut world, c);
        assert_eq!(world.queue_len(), before + 1);
        send_ambient_continue(&mut world, crate::OBJECT_INVALID);
        assert_eq!(world.queue_len(), before + 1);
    }

    /// A bark survives a save with its owner, speaker, conversation and line, and is restored in the exe's order; the manager
    /// zeroes its timers once when the game stops, ends a line only after its voice, and a GUI reply with no text is not taken.
    #[test]
    fn barks_are_saved_restored_and_timed_as_the_manager_does() {
        let e = |owner, timer| BarkEntry {
            owner,
            speaker: 9,
            conversation: "mouse".into(),
            line_text: 77,
            timer,
            pending: false,
            revert_animation: true,
        };
        let saved = write_barks(&[e(1, 2.0), e(2, 3.0)]);
        assert_eq!(
            (saved[1].owner, saved[1].line_text, saved[1].conversation.as_str()),
            (2, 77, "mouse")
        );
        assert_eq!(restored_start(&saved[0]), (1, 9, Some("mouse.dlg".to_string()), 77));
        assert_eq!(
            restore_order(4),
            [0, 3, 2, 1],
            "each take swaps the last into the front"
        );
        let mut m = AmbientManager::default();
        let mut timers = [2.0, 3.0];
        assert!(!m.update(false, &mut timers) && timers == [0.0, 0.0]);
        timers = [1.0, 1.0];
        assert!(
            !m.update(false, &mut timers) && timers == [1.0, 1.0],
            "zeroed only on the first stopped update"
        );
        assert!(m.update(true, &mut timers) && !m.paused);
        let mut b = e(1, 0.5);
        assert_eq!(bark_tick(&mut b, 0.25, false, None), BarkTick::Wait);
        assert_eq!(
            bark_tick(&mut b, 0.5, false, Some(false)),
            BarkTick::Wait,
            "the voice is not finished"
        );
        assert_eq!(
            bark_tick(&mut b, 0.1, false, Some(true)),
            BarkTick::Advance { revert: true }
        );
        b.pending = true;
        assert_eq!(bark_tick(&mut b, 0.1, true, None), BarkTick::PlayLine);
        assert!(!select_response(false, 1.0, false, &[Some(true)], 0), "the lockout");
        assert!(
            !select_response(false, 0.0, false, &[Some(false)], 0),
            "an empty reply is not taken by the GUI"
        );
        assert!(select_response(false, 0.0, true, &[Some(false)], 0));
        assert!(select_response(false, 0.0, false, &[Some(true), None], 0));
        assert_eq!(listener_of(None, 5), 5);
        let mut entered = true;
        assert_eq!(leave_dialogue_mode(&mut entered, false), LeaveMode::Abort);
        assert_eq!(leave_dialogue_mode(&mut entered, false), LeaveMode::Nothing);
    }
}
