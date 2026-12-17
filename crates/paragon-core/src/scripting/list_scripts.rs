//! The add-ins' list scripts: the rows of every `PRCSCR_*.gda` the install has, each a script an area list runs once
//! when it is made (an add-in's promo items, a codex entry, a world map pin, a quest offer). Read 2026-10-23 in the GOG
//! exe by paragon-agent-2's helper (DAOParagonEngine #223):
//!
//! - **The collection** (0x006FBA00, called by `CSAreaList::ReadAreas` 0x006FBFF0 as a list is read, and by the content
//!   reload 0x006031C0): an M2DA built from the prefix "PRCSCR_" alone (`M2DA::M2DA`, so not a table m2da_base
//!   numbers), its rows walked by index 0 to count-1 (its one row vector, sorted by ID). A row is taken when its
//!   AreaListName (hash 0xF41E4134) is "any" or the list's own name (the list's +0x68), both compares ASCII
//!   case-insensitive (0x004C0AA0, 0x004C0A50 over 0x004C0350); its Script (0xF333FE09) is pushed on the list's vector
//!   (+0xCC), except `mem000_additem` while the module's name (`CCModule::ForScript_GetName`, module +0x230) is not
//!   "Single Player" (0x006FBC27-0x006FBC72).
//! - **The run** (0x006FA480): each script of the vector in order, `CVirtualMachine::RunScript(script, the controlled
//!   creature [[app+0xD0]+0x5C] or -1 without an app, 1, 0x50)`: a plain run, no event set (+0x2A8 untouched; 0x50, the
//!   debug log's "[EventType: %i]", is its only use of a type), OBJECT_SELF the controlled creature.
//! - **When:** 0x006FA700, the module's area step, runs them the first time it is called for the list (+0xDC clear, set
//!   after; a new `CSAreaList` starts clear: its constructor 0x006FBE50 zeroes +0xDC); it is called from the world
//!   update 0x0064B010 (through 0x005FE200, with the module's list +0x2CC), which the area-load machine (0x006C8EF0)
//!   calls once in its step 5 (0x006C915E): after step 4's AREALOAD_PRELOADEXIT (38, or 42 from a save) has been queued
//!   and run, before step 8's POSTLOADEXIT (39 or 43). So a journey to another list, a new game and a loaded game run
//!   them; a door within a list does not.
//!
//! The scripts guard themselves (a plot flag each, `prm000_add_*` and the rest): the engine runs them on every new
//! list.

use crate::scripting::events::{Dispatched, Scripts};
use crate::scripting::machine::Machine;
use crate::world::World;

/// The script the runner holds back outside the single player module (0x00B14F70).
const MEMORY_BAND: &str = "mem000_additem";
/// The module the memory band's script is let run in (0x00B14F54).
const SINGLE_PLAYER: &str = "Single Player";
/// The type RunScript is given for its log (0x006FA50F).
const LOG_TYPE: i32 = 0x50;

/// Where the current list is with its scripts: the exe's `CSAreaList` vector (+0xCC) and its run flag (+0xDC).
#[derive(Clone, Debug, Default)]
pub struct ListScripts {
    /// The list the last one was made for, `None` before any.
    made_for: Option<String>,
    state: State,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    /// Run, or none made.
    #[default]
    Done,
    /// A new list, its area's load not yet at step 5.
    Made,
    /// Its area's PRELOADEXIT has run: the scripts run before anything else of the load's.
    Due,
}

impl ListScripts {
    /// The party entered an area of `list`: another list than the one before is a new `CSAreaList`, its flag clear.
    /// An area of no list of the campaign's makes none: the creation screen's `char_stage` is the module's shared stage
    /// (`SharedCharacterStage` at module +0x388, built by 0x007072E0: DAOLib dev/CHARGEN.md), not a `CSAreaList`, so
    /// nothing runs there before creation clears the hero's inventory (`Chargen_ClearInventory`), and the list stays.
    /// Answers whether a new list was made.
    pub(crate) fn entered(&mut self, list: Option<String>) -> bool {
        let Some(list) = list else { return false };
        if self.made_for.as_deref() == Some(list.as_str()) {
            return false;
        }
        self.made_for = Some(list);
        self.state = State::Made;
        true
    }

    /// An area's PRELOADEXIT (38 or 42) has been delivered: the load is at its step 5.
    pub(crate) fn preload_ran(&mut self) {
        if self.state == State::Made {
            self.state = State::Due;
        }
    }

    /// Whether the scripts are to run now.
    pub(crate) fn due(&self) -> bool {
        self.state == State::Due
    }
}

/// The module's shared character stage, where creation and the party picker stand (module +0x350's name, default
/// `char_stage` at 0x00C35E00; DAOLib dev/CHARGEN.md). The exe builds it as a `SharedCharacterStage` (0x007072E0, held
/// at module +0x388), not as a `CSAreaList`, so entering it makes no list and runs no list scripts. That the module's
/// +0x350 is the default in the single player campaign is \[I\].
const SHARED_STAGE: &str = "char_stage";

/// Whether an area (by its tag) is the module's shared character stage.
pub(crate) fn is_shared_stage(tag: &str) -> bool {
    tag.eq_ignore_ascii_case(SHARED_STAGE)
}

/// `CSAreaList::CollectPRCScripts` (0x006FBA00): the scripts a list takes from the merged `PRCSCR_` table (its rows,
/// read by data's `list_scripts`), in order, those of "any" or the list's name, the memory band's only in the single
/// player module. Empty scripts are dropped (the engine would push them and run nothing).
pub(crate) fn list_scripts_of(rows: &[(i32, String, String)], list: &str, module_name: &str) -> Vec<String> {
    rows.iter()
        .filter(|(_, area, _)| area.eq_ignore_ascii_case("any") || area.eq_ignore_ascii_case(list))
        .filter(|(_, _, script)| {
            !script.eq_ignore_ascii_case(MEMORY_BAND) || module_name.eq_ignore_ascii_case(SINGLE_PLAYER)
        })
        .map(|(_, _, script)| script.clone())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Runs the current list's scripts (0x006FA480) where they are due, and marks them run.
pub(crate) fn run_due(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: &dyn crate::world::game::Data,
    done: &mut Dispatched,
) {
    if !world.module_lists().list_scripts.due() {
        return;
    }
    world.module_lists_mut().list_scripts.state = State::Done;
    let list = world.module_lists().list_scripts.made_for.clone().unwrap_or_default();
    let names = list_scripts_of(&data.list_scripts(), &list, &world.module_lists().module_name);
    // OBJECT_SELF the controlled creature, read once before the first (0x006FA4C1).
    let caller = crate::game::party::selection::controlled(world.party_state());
    for name in names {
        let Some(script) = scripts.load_list_script(&name) else {
            done.log.push(format!("no list script {name}"));
            continue;
        };
        let mut functions = crate::scripting::delivery::functions(world);
        functions.game.scripts = Some(&mut *scripts);
        functions.game.tables = data;
        let mut machine = Machine::default();
        machine.caller = caller;
        let result = machine.run(&script, &mut functions);
        done.log.append(&mut functions.game.take_printed());
        done.ran.push((name, caller, LOG_TYPE, result));
    }
}
