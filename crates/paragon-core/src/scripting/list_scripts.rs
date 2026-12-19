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
    /// The names are compared without ASCII case: a list is named by a `CResRef`, lowered as it is set (`tolower` in
    /// `CResRef::SetFromWString` 0x00A2A220, the arrival's at 0x006C7080 against the current list's). An area the
    /// campaign's tree names no list for is of the list named "" (`Some("")`): its `.lst` is not there to read, and
    /// `CSAreaList::ReadAreas` (0x006FBFF0) collects the scripts before it looks (`CollectPRCScripts` its first call),
    /// so the rows of "any" run for it too.
    ///
    /// `None` is the module's shared character stage ([`is_shared_stage`]), which makes none: it is a
    /// `SharedCharacterStage` (module +0x388, built by 0x007072E0: DAOLib dev/CHARGEN.md), not a `CSAreaList`, so
    /// nothing runs there before creation clears the hero's inventory (`Chargen_ClearInventory`), and the list stays.
    /// Answers whether a new list was made.
    pub(crate) fn entered(&mut self, list: Option<String>) -> bool {
        let Some(list) = list else { return false };
        if self
            .made_for
            .as_deref()
            .is_some_and(|made| made.eq_ignore_ascii_case(&list))
        {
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

/// Whether an area (by its tag) is the module's shared character stage, where creation and the party picker stand: the
/// area of the module's stage name (+0x350, [`crate::gui::Interface::party_picker_area`]), which the module's script
/// gives in its `EVENT_TYPE_MODULE_GETCHARSTAGE` (SetPartyPickerStage 0x0065F8F0) and `CCModule::Load` (0x00605430)
/// makes the default name only where it is left empty, as here. The exe builds that area as a `SharedCharacterStage`
/// (0x007072E0, held at module +0x388; DAOLib dev/CHARGEN.md), not as a `CSAreaList`, so entering it makes no list and
/// runs no list scripts.
pub(crate) fn is_shared_stage(world: &World, tag: &str) -> bool {
    let named = world.interface().party_picker_area.as_str();
    let stage = if named.is_empty() {
        crate::world::area::DEFAULT_CHAR_STAGE_NAME
    } else {
        named
    };
    tag.eq_ignore_ascii_case(stage)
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

/// Runs the current list's scripts (0x006FA480) where they are due, and marks them run. Each is `RunScript(script,
/// controlled, 1, 0x50)` (0x00A31E70): OBJECT_SELF counts as valid whoever is controlled, nobody (-1) too, the third
/// argument being a plain 1 and no test of the id; and the script runs under the name its row gives, in the row's own
/// case (`LoadScript` 0x00A2DC10 keeps the name it is handed), which GetCurrentScriptName answers.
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
        machine.set_self_valid(true); // RunScript's third argument, `PUSH 0x1` at 0x006FA511
        let result = machine.run_as(&script, &name, &mut functions);
        done.log.append(&mut functions.game.take_printed());
        done.ran.push((name, caller, LOG_TYPE, result));
    }
}

#[cfg(test)]
mod tests {
    use super::{ListScripts, is_shared_stage, run_due};
    use crate::game::items::{ItemData, ItemTemplate};
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        GET_CURRENT_SCRIPT_NAME, GET_ITEM_POSSESSED_BY, OBJECT_TO_STRING, PRINT_STRING,
    };
    use crate::scripting::contract_tests::{action, calling};
    use crate::scripting::events::{Dispatched, Scripts};
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// A list is named without ASCII case (`CResRef::SetFromWString` 0x00A2A220 lowers it), so the same list in
    /// another case is not a new one; an area of no list name is of the list named "", a list like any other; and the
    /// stage (`None`) makes none and leaves the list that was.
    #[test]
    fn a_list_is_new_by_its_name_without_case_and_the_unnamed_list_is_one() {
        let mut lists = ListScripts::default();
        for (case, entered, new) in [
            ("the first list", Some("Cam100Ar"), true),
            ("the same list in another case", Some("cam100ar"), false),
            ("the stage", None, false),
            ("back from the stage", Some("CAM100AR"), false),
            ("an area of no list name", Some(""), true),
            ("another such area", Some(""), false),
            ("a named list after it", Some("cam100ar"), true),
        ] {
            assert_eq!(lists.entered(entered.map(str::to_owned)), new, "{case}");
        }
    }

    /// The stage is the area of the module's stage name (+0x350), the default name only where that is empty
    /// (`CCModule::Load` 0x00605430).
    #[test]
    fn the_shared_stage_is_the_area_of_the_modules_stage_name() {
        let (mut w, _) = crate::test_support::world();
        assert!(is_shared_stage(&w, "Char_Stage"), "the name the module starts with");
        w.interface_mut().party_picker_area = "My_Stage".into();
        assert!(is_shared_stage(&w, "my_stage"), "the name its script gave, in any case");
        assert!(!is_shared_stage(&w, "char_stage"), "no longer the default's area");
        w.interface_mut().party_picker_area.clear();
        assert!(is_shared_stage(&w, "char_stage"), "an empty name is the default's");
        assert!(!is_shared_stage(&w, ""), "an area of no tag is not the stage");
    }

    /// Entering the area of the module's own stage name makes no list, where the default's area then makes one; and an
    /// area the campaign names no list for makes the list of no name, once.
    #[test]
    fn entering_the_modules_stage_makes_no_list_and_an_unlisted_area_makes_the_unnamed_one() {
        let (mut w, _) = crate::test_support::world();
        w.interface_mut().party_picker_area = "my_stage".into();
        let [stage, default_stage, loose, other] =
            ["My_Stage", "char_stage", "loose", "other"].map(|tag| w.add(ObjectType::Area, tag, tag, 0, Vec3::ZERO));
        let made = |w: &mut crate::world::World, area: u32| {
            w.module_lists_mut().area_cursor = 2;
            w.enter(area);
            // A list made starts its step at its first entry (0x006FBEA7).
            w.module_lists().area_cursor == 0
        };
        assert!(!made(&mut w, stage), "the module's stage");
        assert!(made(&mut w, loose), "an area of no list: the list of no name");
        assert_eq!(w.current_list(), None, "which is no list to search by");
        assert!(!made(&mut w, other), "another area of no list: the same list");
        assert!(!made(&mut w, stage), "the stage again");
        w.get_mut(default_stage).unwrap().list = "al_stage".into();
        assert!(made(&mut w, default_stage), "the default name's area is a list's here");
    }

    /// The install's scripts as a host holds them: one script kept under a lowered name, found by a name in any case.
    struct Lowered(Arc<Script>);

    impl Scripts for Lowered {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            name.eq_ignore_ascii_case(&self.0.name).then(|| self.0.clone())
        }
    }

    /// One row of "any" naming a script.
    struct OneRow(&'static str);

    impl crate::world::game::Data for OneRow {
        fn list_scripts(&self) -> Vec<(i32, String, String)> {
            vec![(1, "any".into(), self.0.into())]
        }
    }

    /// `RunPRCScripts` (0x006FA480) runs each script as `RunScript(script, controlled, 1, 0x50)`: under the name the
    /// row gives, in its case (`LoadScript` 0x00A2DC10), and with OBJECT_SELF valid though nobody is controlled (the
    /// `PUSH 0x1` at 0x006FA511), so a command that asks for a valid self (GetItemPossessedBy 0x0065CBA0) answers.
    #[test]
    fn a_list_script_runs_under_its_rows_name_with_a_valid_self_though_nobody_is_controlled() {
        let (mut w, area) = crate::test_support::world();
        let holder = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let band = w.add(ObjectType::Item, "band", "", area, Vec3::ZERO);
        w.insert_part(
            band,
            ItemData::of(&ItemTemplate {
                stack: 1,
                ..Default::default()
            }),
        );
        w.with_installed_tables(|f| crate::game::items::inventory::put_in(f, holder, band));
        w.party_state_mut().selection.put(&[]);
        let ops = [
            vec![
                Op::Const(Value::Int(0)),
                action(GET_CURRENT_SCRIPT_NAME, 0),
                action(PRINT_STRING, 2),
                Op::Const(Value::Int(0)),
            ],
            calling(
                GET_ITEM_POSSESSED_BY,
                2,
                &[Value::Object(holder), Value::String("band".into())],
            ),
            vec![action(OBJECT_TO_STRING, 1), action(PRINT_STRING, 2), Op::Retn],
        ]
        .concat();
        let mut scripts = Lowered(Arc::new(Script::assemble("prm000_add_band", ops)));
        let lists = &mut w.module_lists_mut().list_scripts;
        assert!(lists.entered(Some(String::new())));
        lists.preload_ran();
        let mut done = Dispatched::default();
        run_due(&mut w, &mut scripts, &OneRow("PRM000_Add_Band"), &mut done);
        assert_eq!(done.ran.len(), 1);
        assert_eq!(done.ran[0].0, "PRM000_Add_Band");
        assert_eq!(done.ran[0].1, OBJECT_INVALID, "nobody controlled");
        assert!(done.ran[0].3.is_ok(), "{:?}", done.ran[0].3);
        // ObjectToString (0x0064F890) prints the id as a signed int.
        assert_eq!(done.log, ["PRM000_Add_Band".to_owned(), (band as i32).to_string()]);
    }
}
