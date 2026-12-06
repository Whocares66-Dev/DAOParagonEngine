//! What a line's condition, action and switches do, and which of a line's children may follow it.
//!
//! Every walk of a conversation asks the same few questions of its lines, in the exe's order:
//! 1. may this line be offered (`IsLineAvailable` 0x007F0D30)? Its condition script runs, then its plot flag is read
//!    whatever the script answered, then its visibility is asked; the line is available when all hold and fewer than
//!    [`PASS_LIMIT`] lines have been passed over in a row ([`is_line_available`]);
//! 2. which of a list comes first (`FirstAvailable` 0x007F1100)? The first available one of the kind wanted, every one
//!    before it having had its condition run ([`first_available`]);
//! 3. what does playing a line do? It is marked seen ([`spoken`]), then its action runs: the two globals the scripts read
//!    are set, its script runs on the owner, then its plot flag is set to its value whatever the script did
//!    ([`run_action`], `RunAction` 0x007EEDC0);
//! 4. what do its switches do (`ApplyLineActiveSwitches` 0x007F0620)? Each object named is activated or deactivated as the
//!    line is played or as the walk leaves it ([`switch`]);
//! 5. is the line shown at all, or passed over ([`passed_over`]), and which replies does a shown one offer
//!    ([`offered_replies`])?
//!
//! The conversation's walk ([`crate::conversation::walk`]) asks these; the scripts and plots are reached through
//! [`Scripts`], the talk tables through the walk's [`crate::conversation::Files`].

use super::file::{Check, FileLine, Switch, Visibility, line_at};
use super::globals::ConversationGlobals;
use super::{Scripts, tags};
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::collections::HashSet;

/// `IsLineAvailable` fails once this many lines were passed over in a row (`Conversation` +0x90, 0x007F0D30).
pub const PASS_LIMIT: u32 = 1000;

/// The line's script condition (`RunLineConditionScript` 0x007F0420; the script must run, answer an int and not 0). It first
/// sets the client app's +0x210 to the condition's parameter and +0x214 to the line's own ConversationLineAmbient, whether or
/// not it has a script (stores at 0x007F0486 and 0x007F04CA). No script is true. A script that cannot be run is false.
pub fn script_holds(world: &mut World, scripts: &mut dyn Scripts, owner: u32, l: &FileLine) -> bool {
    let check = &l.condition;
    world.conversation_state_mut().globals = ConversationGlobals {
        parameter: check.parameter,
        ambient: l.ambient,
    };
    if check.script.is_empty() {
        return true;
    }
    matches!(scripts.run(world, &check.script, owner), Ok(Some(answer)) if answer != 0)
}

/// The line's plot condition (`PlotConditionHolds` 0x007EF090): no plot is true, else the flag's value (the plot's script
/// called, as the engine's GetPlotFlag does) is the test. A flag the line lacks is 0 (LineCondPlotFlag 0x007EF740), asked as
/// any other: GetPlotFlag's answer decides.
pub fn plot_holds(world: &mut World, scripts: &mut dyn Scripts, owner: u32, l: &FileLine) -> bool {
    let check = &l.condition;
    if check.plot.is_empty() {
        return true;
    }
    let set = scripts.plot_flag(world, &check.plot, check.flag, owner);
    set == (check.test != 0)
}

/// Whether a line's visibility lets it be offered: not yet spoken in this conversation (`once`, by index), or in this game
/// (the party's seen lines, `ConversationState::lines_spoken`, by text; 0x007F05B0, 0x007F0C80).
pub fn visible(world: &World, once: &HashSet<u32>, i: u32, l: &FileLine) -> bool {
    match Visibility::of(l.visibility) {
        Visibility::OnceAConversation => !once.contains(&i),
        Visibility::OnceAGame => !world.conversation_state().lines_spoken.contains(&l.text),
        Visibility::Always => true,
    }
}

/// A line spoken, kept where its visibility shows it once (`PlayLine` 0x007F1700 for once a game, then 0x007F1640 for once a
/// conversation).
pub fn spoken(world: &mut World, once: &mut HashSet<u32>, i: u32, l: &FileLine) {
    match Visibility::of(l.visibility) {
        Visibility::OnceAConversation => _ = once.insert(i),
        Visibility::OnceAGame => {
            if !world.conversation_state().lines_spoken.contains(&l.text) {
                world.conversation_state_mut().lines_spoken.push(l.text);
            }
        }
        Visibility::Always => {}
    }
}

/// `IsLineAvailable` (0x007F0D30): the script condition, the plot condition, the visibility and fewer than [`PASS_LIMIT`]
/// lines passed over in a row (`passed`), all evaluated and joined with `&`, none skipped: a failed script still has its plot
/// condition asked, and its plot script run.
pub fn is_line_available(
    world: &mut World,
    scripts: &mut dyn Scripts,
    owner: u32,
    spoken: &Spoken,
    i: u32,
    l: &FileLine,
) -> bool {
    let script = script_holds(world, scripts, owner, l);
    let plot = plot_holds(world, scripts, owner, l);
    let unseen = visible(world, &spoken.used, i, l);
    script & plot & unseen & (spoken.passed < PASS_LIMIT)
}

/// The first of `candidates` of the kind wanted (a reply with `player`, else an NPC line) that is available (`FirstAvailable`
/// 0x007F1100 over a children list; `FirstAvailableStart` 0x007F14D0 over the starting list). The conditions are run in the
/// list's order up to the first that holds.
/// What a conversation's walk has said so far, which every line's availability asks: the once-a-conversation lines used,
/// by index (`Conversation` +0x60, `MarkLineUsedThisConversation` 0x007F1640), and the lines passed over in a row (+0x90,
/// against [`PASS_LIMIT`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spoken {
    pub used: HashSet<u32>,
    pub passed: u32,
}

pub fn first_available(
    world: &mut World,
    scripts: &mut dyn Scripts,
    owner: u32,
    lines: &[Option<FileLine>],
    candidates: &[u32],
    player: bool,
    spoken: &Spoken,
) -> Option<u32> {
    candidates.iter().copied().find(|&i| {
        line_at(lines, i).is_some_and(|l| l.player == player && is_line_available(world, scripts, owner, spoken, i, l))
    })
}

/// A conversation's action (`RunAction` 0x007EEDC0: a line's, a reply's through 0x007F0560, the end's through
/// `~Conversation` 0x007F0F50), in its order: the client app's +0x210 = the action's parameter (0x007EEDF1), +0x214 = the
/// conversation's ambient flag (+0x35, 0x007EEE00), neither put back after; its script, if it names one, run with the owner
/// as OBJECT_SELF; then, whatever the script did, a plot named has its flag set to the test (0x007EEE59): the test is the
/// value written, not a condition. It answers whether the script could be run (RunScript's 1 after a balanced run, 0 for a
/// missing script or an aborted run, 0x00A31E70), not what the script returned. `SetPlotFlag` (0x0075F7E0) itself does
/// nothing for a flag its plot does not list.
pub fn run_action(world: &mut World, scripts: &mut dyn Scripts, owner: u32, check: &Check, ambient: bool) -> bool {
    world.conversation_state_mut().globals = ConversationGlobals {
        parameter: check.parameter,
        ambient,
    };
    let ran = check.script.is_empty() || scripts.run(world, &check.script, owner).is_ok();
    if !check.plot.is_empty() {
        scripts.set_plot_flag(world, &check.plot, check.flag, check.test != 0, owner);
    }
    ran
}

/// A line's switches of one phase (`ApplyLineActiveSwitches` 0x007F0620; the line's play is phase 0, the walk leaving it
/// phase 1): each tag resolved against the owner as a speaker's is, inactive objects included
/// ([`tags::resolve_object_tag`] with includeInactive 1), and only a creature activated or deactivated through its SetActive
/// (`CCCreature::SetActive` 0x006B5D90: [`crate::world::objects::script_commands::set_active`], so an active party
/// member is not deactivated, a pending deactivation is taken back, and a deactivation clears the creature's commands),
/// its effects taken off or resumed inside the call with the install's tables ([`Scripts::with_game`]). A number the
/// file uses for no switch switches nothing.
pub fn switch(world: &mut World, scripts: &mut dyn Scripts, owner: u32, l: &FileLine, at_start: bool) {
    for (tag, value) in &l.switches {
        let Some(switch) = Switch::of(*value).filter(|s| s.at_start == at_start) else {
            continue;
        };
        let found = tags::resolve_object_tag(world, tag, owner, true);
        if let Some(id) = found.filter(|&id| world.get(id).is_some_and(|o| o.kind == ObjectType::Creature)) {
            scripts.with_game(world, &mut |game| {
                crate::world::objects::script_commands::set_active(game, id, switch.activate)
            });
        }
    }
}

/// Whether an NPC line is passed over (not shown, but marked and its action run): its Skip set, or no text and no cut
/// (`PlayLine` 0x007F20EC to 0x007F2107); an ambient line on no text alone (0x007F207B).
pub fn passed_over(text_empty: bool, l: &FileLine) -> bool {
    !l.player
        && if l.ambient {
            text_empty
        } else {
            l.skip || (text_empty && !l.cutscene)
        }
}

/// A reply the dialogue offers: a reply line of the file, or the continue with no line behind it (the exe's -1 in the reply
/// vector: a shown line with no available reply at all).
pub const NO_REPLY: u32 = u32::MAX;

/// The replies a shown line offers, from its available ones in the file's order (`Conversation::OfferReplies` 0x007F1A40,
/// then `GameModeDialog::ShowResponses` 0x00690B70): every available reply with text (in a bark every one, whatever its
/// text); where there are none, the first empty available reply alone (the continue), or [`NO_REPLY`] when the line has no
/// available reply at all. Then `ShowResponses` puts the first with FastPath (12215, 0x00690C9D) at the top, the rest after
/// it in the file's order. `reply` gives each index's (has text, fast path).
pub fn offered_replies(available: &[u32], ambient: bool, reply: impl Fn(u32) -> (bool, bool)) -> Vec<u32> {
    let mut offered: Vec<u32> = available.iter().copied().filter(|&i| ambient || reply(i).0).collect();
    if offered.is_empty() {
        offered.push(
            available
                .iter()
                .copied()
                .find(|&i| !ambient && !reply(i).0)
                .unwrap_or(NO_REPLY),
        );
    }
    // ShowResponses' first loop stops at a -1 entry; its FastPath test is on the replies' own flag.
    if let Some(at) = offered.iter().position(|&i| i != NO_REPLY && reply(i).1) {
        let fast = offered.remove(at);
        offered.insert(0, fast);
    }
    offered
}

/// Whether an empty reply reads "(Continue.)" and waits for its click (`GameModeDialog::ShowResponses` 0x00690B70 sets
/// +0x1B4): the NPC line's NoVOIngame (`OfferReplies` 0x007F1E19), cleared where the line's cut player (+0x208) does not
/// play until its voice (its +0x11C is 0, 0x00690BB4). `cut_play_until_vo` is that player's byte, none without a cut.
pub fn continue_waits_for_click(no_vo_in_game: bool, cut_play_until_vo: Option<bool>) -> bool {
    no_vo_in_game && cut_play_until_vo != Some(false)
}
