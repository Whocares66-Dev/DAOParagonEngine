//! The plots page's requirements (the plot manager, the journal and the codex as the exe has them, GOG 1.05), each the
//! description of the one test that checks it, a file a mechanism under `contract_tests/`: finding a plot, a flag read and
//! set, the plot script's event, what a set tells the player, the journal's own rules, a new game, a load and a save, and
//! the plot script commands. A test reaches the game through the area's one helper file
//! ([`crate::world::objects::placeable::contract_support`]): a flag read or set as a rule called on the call it gives (as
//! a script command, a conversation's line or the job board reaches it), a journal rule called on that call or on the
//! world's journal (as a set or a load reaches it), a script command run as a script runs it; and reads what a script,
//! the journal's screen, the alerts or a save is given.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance. Several cases of one requirement are one test with a named
//! case table. A test that states Paragon's own side of an item of the open list begins "Open item N:".
//!
//! # Components
//!
//! The subject of every sentence is one of these, the module that holds the rule:
//!
//! - the plot manager: `PlotManager` (world/plots/manager.rs, flags.rs and told.rs: `FindPlot` 0x0075E850, `GetPlotFlag`
//!   0x0075EA60, `SetPlotFlag` 0x0075F7E0 and what a set tells, `LoadPlotResources` 0x0075DB80, `Load` 0x0075E300,
//!   `WriteToSave` 0x0075CE00, the root walk 0x0075EE60) and the plot script it runs (`Plots::RunPlotScript` 0x0075BEA0);
//! - the journal: `Journal` (world/plots/journal.rs and saves.rs: `UpdateEntry` 0x006F5040, `AddEntry` 0x006F1CF0,
//!   `CompletePlot` 0x006F5380, `CompletePlotGroup` 0x006F5DA0, `RemovePlot` 0x006EF5E0, `SetActivePlot` 0x006F4080,
//!   `AddPlotGroup` 0x006F1DF0 with `PlotGroup::AssignIdIfUnset` 0x006EB5C0, `ReadFromSave` 0x006F7290, `WriteToSave`
//!   0x006ED770, `AddPlotDestination` 0x006F6130);
//! - the codex: `Journal::UpdateCodexEntry` 0x006F42D0, `AddCodexEntry` 0x006F4150 and `SortCodexEntries` 0x006F5750
//!   (world/codex.rs);
//! - the script command: the plot commands' own pops and pushes (scripting/commands/world/plots.rs and plot_flags.rs:
//!   `GetPartyPlotFlag` 0x00660200, `SetPartyPlotFlag` 0x0065FB90, `GetPlotGUID` 0x0065FE60, `GetPlotFlagRewardID`
//!   0x00660100, the name getters).
//!
//! # Lodged elsewhere
//!
//! The conversation records the journal keeps (`AddConversationLine` 0x006F25E0, `AddPlayerConversationLine` 0x006F26B0,
//! `BeginConversationRecord` 0x006F4A40 and their load) are the conversation page's: their tests stay in journal.rs's test
//! module until the conversation's rollout. GetPlotSummary's cut (0x006640B0) is asked by scripting's
//! scripting/commands/world/tables.rs.
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! 1. Property 10 of the page: a save whose completed quests hold a part that moved with its quest loads with that part
//!    back among the quests in progress, Completed and Updated set (`Journal::ReadFromSave` 0x006F7290 replays a completed
//!    entry through `UpdateEntry` then `CompletePlot`, which only marks an entry with a parent, 0x006F541B). Read, not seen
//!    in play: it reads as a bug of the game; saves.rs asks it, ignored, until the running game shows it.
//! 2. The save's order of the plots: the exe writes its hash map's order (buckets by the CRC-32 of the GUID's code units,
//!    0x00A28B50; `WriteToSave` 0x0075CE00), Paragon the order the plots were entered (manager.rs). No requirement states
//!    the order; saves.rs compares the plots written as a set.
//! 3. The resref walk's order: `FindPlot` (0x0075E980) and `ForScript_GetPlotGUID` (0x0075CB30) take the first plot of a
//!    resref in the hash map's order, Paragon the first entered. They differ only for two plots of one resref; the test
//!    of that case is named by this item.
//! 4. The group counter: `g_plotGroupLastId` (0x00C04410) is one per process, Paragon's one per journal
//!    (`Journal::plot_group_last_id`). The numbers differ after a second game in one run; their order within a game does
//!    not, and the requirements state that order.
//! 5. The object's destination byte (`CCObject` +0x259, `SetPlotDestination` 0x0069F1E0) is not kept, and the shown lists
//!    (`RebuildPlotDestinations` 0x006F20E0, `RebuildPlotGivers` 0x006F1FE0) are computed when read rather than rebuilt at
//!    the exe's causes; the requirements state the destination map only.
//! 6. Paragon's plot scripts asking one another stop sixteen deep (`DEPTH`, flags.rs), and the parent walks are bounded
//!    (manager.rs's root walk, journal.rs's root of an entry); the exe has no bound (0x0075BEA0, 0x0075EE60, 0x006F5380).
//!    The root walk's row "a plot that is its own parent still ends" states Paragon's side.
//! 7. The load's `filed` test in the app (save/savegame.rs) drops saved quests whose plot has no flag with text, where
//!    `ReadFromSave` (0x006F7290) replays every saved entry; the core's read states the exe's replay.
//! 8. Events 98 and 100 are queued with no delay (`AddEventDeltaTime(0, 0, ...)` 0x006F5726); that they go in behind what
//!    is already due is the world-state page's (the queue's order), not stated here.

use crate::world::objects::placeable::contract_support::*;

mod commands;
mod find;
mod flags;
mod journal;
mod saves;
mod script;
mod told;
