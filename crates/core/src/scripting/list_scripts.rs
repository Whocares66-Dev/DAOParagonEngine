//! The add-ins' list scripts: the rows of every `PRCSCR_*.gda` the install has, each a script an area list runs once
//! when it is made (an add-in's promo items, a codex entry, a world map pin, a quest offer). Read 2026-10-23 in the GOG
//! exe by paragon-agent-2's helper (DAOParagonEngine #223):
//!
//! - **The collection** (0x006FBA00, called by `CSAreaList::ReadAreas` 0x006FBFF0 as a list is read, and by the
//!   content reload 0x006031C0): an M2DA built from the prefix "PRCSCR_" alone (`M2DA::M2DA`, so not a table m2da_base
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
//!   update 0x0064B010 (through 0x005FE200, with the module's list +0x2CC), which the area-load machine (0x006C8EF0) calls once in its step 5
//!   (0x006C915E): after step 4's AREALOAD_PRELOADEXIT (38, or 42 from a save) has been queued and run, before step 8's
//!   POSTLOADEXIT (39 or 43). So a journey to another list, a new game and a loaded game run them; a door within a list
//!   does not.
//!
//! The scripts guard themselves (a plot flag each, `prm000_add_*` and the rest): the engine runs them on every new list.

use crate::scripting::commands::Functions;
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
/// +0x350 is the default in the single player campaign is [I].
const SHARED_STAGE: &str = "char_stage";

/// Whether an area (by its tag) is the module's shared character stage.
pub(crate) fn is_shared_stage(tag: &str) -> bool {
    tag.eq_ignore_ascii_case(SHARED_STAGE)
}

/// The scripts a list takes from the table (0x006FBA00): its rows in order, those of "any" or the list's name, the
/// memory band's only in the single player module. Empty scripts are dropped (the engine would push them and run
/// nothing).
pub fn list_scripts_of(rows: &[(i32, String, String)], list: &str, module_name: &str) -> Vec<String> {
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
    data: Option<&dyn crate::world::game::Data>,
    done: &mut Dispatched,
) {
    if !world.list_scripts.due() {
        return;
    }
    world.list_scripts.state = State::Done;
    let Some(data) = data else { return };
    let list = world.list_scripts.made_for.clone().unwrap_or_default();
    let names = list_scripts_of(&data.list_scripts(), &list, &world.module_name);
    // OBJECT_SELF the controlled creature, read once before the first (0x006FA4C1).
    let caller = crate::game::party::selection::controlled(world);
    for name in names {
        let Some(script) = scripts.load_list_script(&name) else {
            done.log.push(format!("no list script {name}"));
            continue;
        };
        let mut functions = Functions::new(world);
        functions.scripts = Some(&mut *scripts);
        functions.data = Some(data);
        let mut machine = Machine::default();
        machine.caller = caller;
        let result = machine.run(&script, &mut functions);
        done.log.append(&mut functions.log);
        done.ran.push((name, caller, LOG_TYPE, result));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::events::{EventData, Queued};
    use crate::scripting::machine::{Op, Script};
    use crate::world::state::object::ObjectType;
    use std::collections::HashMap;
    use std::sync::Arc;

    fn rows() -> Vec<(i32, String, String)> {
        [
            (50, "any", "mem000_additem"),
            (52, "ANY", "prm000_add_wolfcharm"),
            (71, "cam100ar_camp_plains", "prm000_add_bodahn2"),
            (10101, "Orz06al_Orzammar_Mines", "orz510_shale_open_cadash"),
            (10105, "any", ""),
        ]
        .into_iter()
        .map(|(i, a, s)| (i, a.to_owned(), s.to_owned()))
        .collect()
    }

    #[test]
    fn a_list_takes_the_rows_of_any_and_of_its_name_in_order_and_the_memory_band_only_in_single_player() {
        assert_eq!(
            list_scripts_of(&rows(), "orz06al_orzammar_mines", "Single Player"),
            ["mem000_additem", "prm000_add_wolfcharm", "orz510_shale_open_cadash"]
        );
        assert_eq!(
            list_scripts_of(&rows(), "pre01al_kings_camp", "single player"),
            ["mem000_additem", "prm000_add_wolfcharm"]
        );
        assert_eq!(
            list_scripts_of(&rows(), "pre01al_kings_camp", "Awakening"),
            ["prm000_add_wolfcharm"]
        );
    }

    fn collect(rows: &[(i32, &str, &str)], list: &str, module: &str) -> Vec<String> {
        let rows: Vec<(i32, String, String)> = rows.iter().map(|&(i, a, s)| (i, a.to_owned(), s.to_owned())).collect();
        list_scripts_of(&rows, list, module)
    }

    /// 0x006FBBD4 (0x004C0AA0): a row of "any", in any ASCII case, gives its script to every list.
    #[test]
    fn collect_prc_scripts_0x006fba00_an_any_row_gives_its_script_to_every_list() {
        let rows = [(1, "any", "a"), (2, "AnY", "b")];
        for list in ["l1", "l2", "any_other"] {
            assert_eq!(collect(&rows, list, SINGLE_PLAYER), ["a", "b"]);
        }
    }

    /// 0x006FBBE9 (0x004C0A50): a row of the list's own name, in any ASCII case, gives its script to that list alone;
    /// a name that is a prefix of it, or has it as one, does not.
    #[test]
    fn collect_prc_scripts_0x006fba00_a_row_of_the_lists_name_gives_its_script_to_that_list_only() {
        let rows = [
            (1, "CAM100AR", "mine"),
            (2, "cam100", "short"),
            (3, "cam100ar_x", "long"),
        ];
        assert_eq!(collect(&rows, "cam100ar", SINGLE_PLAYER), ["mine"]);
        assert!(collect(&rows, "pre01al", SINGLE_PLAYER).is_empty());
    }

    /// 0x006FBBB2-0x006FBCB6: the rows walked by index, so "any" and named rows interleave in the table's order.
    #[test]
    fn collect_prc_scripts_0x006fba00_keeps_the_tables_row_order_across_any_and_named_rows() {
        let rows = [
            (1, "l", "first"),
            (2, "any", "second"),
            (3, "other", "x"),
            (4, "l", "third"),
            (5, "any", "fourth"),
        ];
        assert_eq!(
            collect(&rows, "l", SINGLE_PLAYER),
            ["first", "second", "third", "fourth"]
        );
    }

    /// 0x006FBC27-0x006FBC72: the memory band's script, in any ASCII case, is collected only while the module's name is
    /// "Single Player" in any ASCII case.
    #[test]
    fn collect_prc_scripts_0x006fba00_the_memory_band_is_collected_only_in_single_player() {
        let rows = [(1, "any", MEMORY_BAND), (2, "any", "MEM000_AddItem")];
        assert_eq!(collect(&rows, "l", SINGLE_PLAYER), [MEMORY_BAND, "MEM000_AddItem"]);
        assert_eq!(collect(&rows, "l", "SINGLE PLAYER"), [MEMORY_BAND, "MEM000_AddItem"]);
        assert!(collect(&rows, "l", "Awakening").is_empty());
        assert!(collect(&rows, "l", "Single Player 2").is_empty());
        assert!(collect(&rows, "l", "").is_empty());
    }

    /// 0x006FBC3A: a script other than the memory band is collected whatever the module's name.
    #[test]
    fn collect_prc_scripts_0x006fba00_other_scripts_are_collected_in_any_module() {
        let rows = [(1, "any", "prm000_add_x"), (2, "l", "mem000_additem_2")];
        for module in [SINGLE_PLAYER, "Awakening", ""] {
            assert_eq!(collect(&rows, "l", module), ["prm000_add_x", "mem000_additem_2"]);
        }
    }

    /// A list no row names, with no "any" rows, collects nothing.
    #[test]
    fn collect_prc_scripts_0x006fba00_a_list_no_row_names_collects_nothing() {
        let rows = [(1, "other", "x"), (2, "another", "y")];
        assert!(collect(&rows, "l", SINGLE_PLAYER).is_empty());
        assert!(collect(&[], "l", SINGLE_PLAYER).is_empty());
    }

    /// Whether a row of AreaListName `area` is taken for the list `list` (0x004C0AA0 over 0x004C0350).
    fn taken(area: &str, list: &str) -> bool {
        let rows = [(1, area.to_owned(), "s".to_owned())];
        list_scripts_of(&rows, list, SINGLE_PLAYER) == ["s"]
    }

    #[test]
    fn names_of_other_lengths_are_never_equal_even_as_a_prefix() {
        assert!(!taken("orz06", "orz06al"));
        assert!(!taken("orz06al", "orz06"));
        assert!(!taken("anyway", "pre01al"));
        assert!(!taken("an", "pre01al"));
    }

    #[test]
    fn names_differing_only_in_ascii_letter_case_are_equal() {
        assert!(taken("ORZ06AL_Orzammar_MINES", "orz06al_orzammar_mines"));
        assert!(taken("orz06al", "OrZ06Al"));
        assert!(taken("aNy", "pre01al"));
    }

    #[test]
    fn non_letters_and_non_ascii_letters_must_match_exactly() {
        assert!(!taken("orz_06", "orz-06"));
        assert!(!taken("\u{c9}lan", "\u{e9}lan"));
        assert!(taken("\u{e9}LAN_1", "\u{e9}lan_1"));
    }

    #[test]
    fn only_a_to_z_fold_so_neighbours_of_the_letters_stay_apart() {
        assert!(!taken("@", "`"));
        assert!(!taken("[", "{"));
        assert!(!taken("x@", "x`"));
        assert!(!taken("x[", "x{"));
    }

    /// WideEqualNoCase 0x004C0350: one unit differing after the fold, first, middle or last, makes the names unequal
    /// (0x004C0397); all matching, they are equal (0x004C03A6).
    #[test]
    fn wide_equal_no_case_0x004c0350_one_unit_differing_anywhere_makes_names_unequal() {
        assert!(taken("abcde", "ABCDE"));
        assert!(!taken("xbcde", "ABCDE"));
        assert!(!taken("abxde", "ABCDE"));
        assert!(!taken("abcdx", "ABCDE"));
    }

    #[test]
    fn an_empty_name_equals_no_non_empty_one() {
        assert!(!taken("cam100ar", ""));
        assert!(!taken("", "cam100ar"));
    }

    #[test]
    fn two_empty_names_are_equal() {
        assert!(taken("", ""));
    }

    struct Table(Vec<(i32, String, String)>);

    impl crate::world::game::Data for Table {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn list_scripts(&self) -> Vec<(i32, String, String)> {
            self.0.clone()
        }
    }

    struct Scripted(HashMap<String, Arc<Script>>);

    impl Scripts for Scripted {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    fn queue(world: &mut World, target: u32, kind: i32) {
        let mut event = EventData::new(kind);
        event.target = target;
        let at = world.now;
        world.queue(Queued {
            at,
            event,
            script: None,
        });
    }

    /// Who ran what, in order: the area's load events and the list's scripts between its PRELOADEXIT and POSTLOADEXIT,
    /// once for a list, again for another list, not for a second area of the same list.
    #[test]
    fn a_new_list_runs_its_scripts_once_after_preloadexit_before_postloadexit_on_the_controlled_creature() {
        let mut world = World::default();
        world.module_name = "single player".into();
        let a = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let b = world.add(ObjectType::Area, "b", "b", 0, Vec3::ZERO);
        let c = world.add(ObjectType::Area, "c", "c", 0, Vec3::ZERO);
        world.get_mut(a).unwrap().list = "list_one".into();
        world.get_mut(b).unwrap().list = "list_one".into();
        world.get_mut(c).unwrap().list = "list_two".into();
        for area in [a, b, c] {
            world.get_mut(area).unwrap().script = "area_script".into();
        }
        let hero = world.hero();
        crate::game::party::membership::join_new_game(&mut world);
        let rec = Arc::new(Script::assemble("rec", vec![Op::Retn]));
        let mut scripts = Scripted(
            ["area_script", "mem000_additem", "only_two"]
                .into_iter()
                .map(|n| (n.to_owned(), rec.clone()))
                .collect(),
        );
        let table = Table(vec![
            (50, "any".into(), "mem000_additem".into()),
            (60, "list_two".into(), "only_two".into()),
        ]);
        let mut load = |world: &mut World, area: u32| {
            world.enter(area);
            for kind in [40, 38, 39] {
                queue(world, area, kind);
            }
            crate::scripting::events::dispatch(world, &mut scripts, Some(&table))
                .ran
                .into_iter()
                .map(|(name, by, kind, r)| {
                    assert!(r.is_ok());
                    (name, by, kind)
                })
                .collect::<Vec<_>>()
        };
        let ran = load(&mut world, a);
        let area = |k| ("area_script".to_owned(), a, k);
        assert_eq!(
            ran,
            [area(40), area(38), ("mem000_additem".to_owned(), hero, 0x50), area(39)]
        );
        // The creation screen's stage, even in a list of its own: no `CSAreaList`, nothing run.
        let stage = world.add(ObjectType::Area, "char_stage", "char_stage", 0, Vec3::ZERO);
        world.get_mut(stage).unwrap().script = "area_script".into();
        world.get_mut(stage).unwrap().list = "char_stage".into();
        let ran = load(&mut world, stage);
        assert_eq!(ran.iter().filter(|r| r.2 == 0x50).count(), 0);
        // A door within the list: no new list, nothing run again.
        let ran = load(&mut world, b);
        assert_eq!(ran.iter().filter(|r| r.2 == 0x50).count(), 0);
        // Another list: its own and "any"'s, in the table's order.
        let ran = load(&mut world, c);
        let names: Vec<&str> = ran.iter().filter(|r| r.2 == 0x50).map(|r| r.0.as_str()).collect();
        assert_eq!(names, ["mem000_additem", "only_two"]);
    }

    /// Makes `list` the new current list, brings it to its run (+0xDC clear, the area step at 0x006FA700) and runs
    /// `run_due` once: who ran what, with which caller and log type.
    fn run_list(world: &mut World, scripts: &mut Scripted, table: &Table, list: &str) -> Vec<(String, u32, i32)> {
        world.list_scripts.entered(Some(list.to_owned()));
        world.list_scripts.preload_ran();
        run_again(world, scripts, table)
    }

    /// `run_due` once more, the list as it stands.
    fn run_again(world: &mut World, scripts: &mut Scripted, table: &Table) -> Vec<(String, u32, i32)> {
        let mut done = Dispatched::default();
        run_due(world, scripts, Some(table), &mut done);
        done.ran
            .into_iter()
            .map(|(name, by, kind, r)| {
                assert!(r.is_ok());
                (name, by, kind)
            })
            .collect()
    }

    fn recording(names: &[&str]) -> Scripted {
        let rec = Arc::new(Script::assemble("rec", vec![Op::Retn]));
        Scripted(names.iter().map(|n| ((*n).to_owned(), rec.clone())).collect())
    }

    fn table(rows: &[(i32, &str, &str)]) -> Table {
        Table(rows.iter().map(|&(i, a, s)| (i, a.to_owned(), s.to_owned())).collect())
    }

    /// 0x006FA4D3-0x006FA528: the vector walked from 0 to count-1, each script run once, in the table's order.
    #[test]
    fn run_prc_scripts_0x006fa480_runs_every_script_of_the_list_once_in_order() {
        let mut world = World::default();
        crate::game::party::membership::join_new_game(&mut world);
        let mut scripts = recording(&["s1", "s2", "s3", "x"]);
        let table = table(&[(1, "any", "s1"), (2, "other", "x"), (3, "l", "s2"), (4, "any", "s3")]);
        let ran = run_list(&mut world, &mut scripts, &table, "l");
        let names: Vec<&str> = ran.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(names, ["s1", "s2", "s3"]);
    }

    /// 0x006FA4C1: the controlled creature is read once, before the first script; a script that hands control to
    /// another creature does not change the caller of those after it.
    #[test]
    fn run_prc_scripts_0x006fa480_reads_the_controlled_creature_once_before_the_first() {
        let mut world = World::default();
        crate::game::party::membership::join_new_game(&mut world);
        let hero = world.hero();
        let module = world.module();
        let f = world.add(ObjectType::Creature, "f", "f", module, Vec3::ZERO);
        let switch = Arc::new(Script::assemble(
            "switch",
            vec![
                Op::Const(crate::scripting::value::Value::Object(f)),
                Op::Action {
                    command: crate::scripting::commands::names::SET_PRIMARY_CONTROLLED,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut scripts = recording(&["after"]);
        scripts.0.insert("switch".to_owned(), switch);
        let table = table(&[(1, "any", "switch"), (2, "any", "after")]);
        let ran = run_list(&mut world, &mut scripts, &table, "l");
        assert_eq!(crate::game::party::selection::controlled(&world), f);
        assert_eq!(
            ran,
            [
                ("switch".to_owned(), hero, LOG_TYPE),
                ("after".to_owned(), hero, LOG_TYPE)
            ]
        );
    }

    /// 0x006FA4B7, 0x005D5CAE: with no controlled creature the scripts still run, on OBJECT_INVALID.
    #[test]
    fn run_prc_scripts_0x006fa480_with_no_controlled_creature_runs_on_object_invalid() {
        let mut world = World::default();
        let invalid = crate::scripting::value::OBJECT_INVALID;
        // A default world has the hero selected: empty the selection, so nobody is controlled.
        crate::game::party::selection::set_selection(&mut world, invalid, false);
        assert_eq!(crate::game::party::selection::controlled(&world), invalid);
        let mut scripts = recording(&["s"]);
        let ran = run_list(&mut world, &mut scripts, &table(&[(1, "any", "s")]), "l");
        assert_eq!(ran, [("s".to_owned(), invalid, LOG_TYPE)]);
    }

    /// 0x006FA50F: each run is RunScript's plain run, logged with the type 0x50.
    #[test]
    fn run_prc_scripts_0x006fa480_runs_each_with_log_type_0x50() {
        assert_eq!(LOG_TYPE, 0x50);
        let mut world = World::default();
        crate::game::party::membership::join_new_game(&mut world);
        let mut scripts = recording(&["a", "b"]);
        let ran = run_list(&mut world, &mut scripts, &table(&[(1, "any", "a"), (2, "l", "b")]), "l");
        assert_eq!(ran.len(), 2);
        assert!(ran.iter().all(|r| r.2 == LOG_TYPE));
    }

    /// 0x006FA520-0x006FA528: the loop goes on whatever RunScript answered; a script not there is passed over.
    #[test]
    fn run_prc_scripts_0x006fa480_a_missing_script_does_not_stop_those_after_it() {
        let mut world = World::default();
        crate::game::party::membership::join_new_game(&mut world);
        let mut scripts = recording(&["b"]);
        let table = table(&[(1, "any", "missing"), (2, "any", "b")]);
        world.list_scripts.entered(Some("l".to_owned()));
        world.list_scripts.preload_ran();
        let mut done = Dispatched::default();
        run_due(&mut world, &mut scripts, Some(&table), &mut done);
        let names: Vec<&str> = done.ran.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(names, ["b"]);
        assert!(done.log.iter().any(|l| l.contains("missing")));
    }

    /// 0x006FA4CE: a list of no scripts runs nothing.
    #[test]
    fn run_prc_scripts_0x006fa480_a_list_of_no_scripts_runs_nothing() {
        let mut world = World::default();
        crate::game::party::membership::join_new_game(&mut world);
        let mut scripts = recording(&["x"]);
        let ran = run_list(&mut world, &mut scripts, &table(&[(1, "other", "x")]), "l");
        assert!(ran.is_empty());
    }

    /// The caller's flag (`UpdateStep` 0x006FA700, +0xDC set after the run): the list's scripts run on its first step
    /// only, not again on the next.
    #[test]
    fn run_prc_scripts_0x006fa480_runs_once_for_a_list_not_on_its_next_step() {
        let mut world = World::default();
        crate::game::party::membership::join_new_game(&mut world);
        let mut scripts = recording(&["s"]);
        let table = table(&[(1, "any", "s")]);
        assert_eq!(run_list(&mut world, &mut scripts, &table, "l").len(), 1);
        assert!(run_again(&mut world, &mut scripts, &table).is_empty());
    }

    /// Areas `a` and `b` of "list_one" and `c` of "list_two", the party in the new game's control.
    fn two_lists() -> (World, [u32; 3]) {
        let mut world = World::default();
        let lists = ["list_one", "list_one", "list_two"];
        let areas = lists.map(|list| {
            let o = world.add(ObjectType::Area, list, list, 0, Vec3::ZERO);
            world.get_mut(o).unwrap().list = list.into();
            o
        });
        crate::game::party::membership::join_new_game(&mut world);
        (world, areas)
    }

    /// Enters `area` and brings its load to the area step: the names of the list scripts run there.
    fn enter_and_step(world: &mut World, area: u32, scripts: &mut Scripted, table: &Table) -> Vec<String> {
        world.enter(area);
        world.list_scripts.preload_ran();
        run_again(world, scripts, table).into_iter().map(|r| r.0).collect()
    }

    /// 0x006FBEB8: a new list's run flag (+0xDC) starts clear, so it runs its scripts after the list before ran its own.
    #[test]
    fn cs_area_list_0x006fbe50_a_new_list_starts_with_its_scripts_not_run() {
        let (mut world, [a, _, c]) = two_lists();
        let mut scripts = recording(&["s"]);
        let table = table(&[(1, "any", "s")]);
        assert_eq!(enter_and_step(&mut world, a, &mut scripts, &table), ["s"]);
        assert_eq!(enter_and_step(&mut world, c, &mut scripts, &table), ["s"]);
    }

    /// 0x006FBEA7: a new list's step cursor (+0xC4) starts at 0, whatever the list before had reached.
    #[test]
    fn cs_area_list_0x006fbe50_a_new_list_starts_its_cursor_at_its_first_entry() {
        let (mut world, [a, _, c]) = two_lists();
        world.enter(a);
        world.area_cursor = 3;
        world.enter(c);
        assert_eq!(world.area_cursor, 0);
    }

    /// 0x006FBEB3: a new list's script vector (+0xCC) starts empty: it runs only what is collected for it, none of the
    /// list before's.
    #[test]
    fn cs_area_list_0x006fbe50_a_new_list_runs_none_of_the_previous_lists_scripts() {
        let (mut world, [a, _, c]) = two_lists();
        let mut scripts = recording(&["one", "two"]);
        let table = table(&[(1, "list_one", "one"), (2, "list_two", "two")]);
        assert_eq!(enter_and_step(&mut world, a, &mut scripts, &table), ["one"]);
        assert_eq!(enter_and_step(&mut world, c, &mut scripts, &table), ["two"]);
    }

    /// `CCModule::CreateAreaList` (0x005FE170) makes a list only for a new one: another area of the same list keeps its
    /// flag set and its cursor where it was.
    #[test]
    fn cs_area_list_0x006fbe50_another_area_of_the_same_list_makes_no_new_list() {
        let (mut world, [a, b, _]) = two_lists();
        let mut scripts = recording(&["s"]);
        let table = table(&[(1, "any", "s")]);
        assert_eq!(enter_and_step(&mut world, a, &mut scripts, &table), ["s"]);
        world.area_cursor = 1;
        assert!(enter_and_step(&mut world, b, &mut scripts, &table).is_empty());
        assert_eq!(world.area_cursor, 1);
    }

    /// A world of one list ("list_one", area `a`) and the shared stage (in a list of its own name), every area scripted
    /// with "area_script", the table's "any" row running `rec`; and a loader delivering an area's load events (40, 38,
    /// 39) and answering what ran.
    fn with_stage() -> (World, u32, u32, Scripted, Table) {
        let mut world = World::default();
        world.module_name = SINGLE_PLAYER.into();
        let a = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        world.get_mut(a).unwrap().list = "list_one".into();
        let stage = world.add(ObjectType::Area, SHARED_STAGE, SHARED_STAGE, 0, Vec3::ZERO);
        world.get_mut(stage).unwrap().list = SHARED_STAGE.into();
        for area in [a, stage] {
            world.get_mut(area).unwrap().script = "area_script".into();
        }
        crate::game::party::membership::join_new_game(&mut world);
        let rec = Arc::new(Script::assemble("rec", vec![Op::Retn]));
        let scripts = Scripted(
            ["area_script", "rec"]
                .into_iter()
                .map(|n| (n.to_owned(), rec.clone()))
                .collect(),
        );
        let table = Table(vec![(1, "any".into(), "rec".into())]);
        (world, a, stage, scripts, table)
    }

    fn load_area(world: &mut World, area: u32, scripts: &mut Scripted, table: &Table) -> Vec<(String, u32, i32)> {
        world.enter(area);
        for kind in [40, 38, 39] {
            queue(world, area, kind);
        }
        crate::scripting::events::dispatch(world, scripts, Some(table))
            .ran
            .into_iter()
            .map(|(name, by, kind, r)| {
                assert!(r.is_ok());
                (name, by, kind)
            })
            .collect()
    }

    /// 0x00707346, 0x007073FD: the stage is an area like any other, loaded under its name: its own script gets its
    /// load events, in order.
    #[test]
    fn the_shared_stage_is_an_area_whose_script_gets_its_load_events() {
        let (mut world, _, stage, mut scripts, table) = with_stage();
        let ran = load_area(&mut world, stage, &mut scripts, &table);
        let area = |k| ("area_script".to_owned(), stage, k);
        assert_eq!(ran, [area(40), area(38), area(39)]);
    }

    /// 0x00707346 builds a `CCArea`, not a `CSAreaList` (0x006FBE50): the stage makes no list, runs no list scripts,
    /// and the list the party came from stays the current one, so going back to it runs nothing again.
    #[test]
    fn the_shared_stage_makes_no_list_and_leaves_the_current_one() {
        let (mut world, a, stage, mut scripts, table) = with_stage();
        let listed = |ran: &[(String, u32, i32)]| ran.iter().filter(|r| r.2 == LOG_TYPE).count();
        assert_eq!(listed(&load_area(&mut world, a, &mut scripts, &table)), 1);
        assert_eq!(listed(&load_area(&mut world, stage, &mut scripts, &table)), 0);
        assert_eq!(listed(&load_area(&mut world, a, &mut scripts, &table)), 0);
    }

    /// The stage entered first, before any list: nothing runs there, and the first list entered after is still new.
    #[test]
    fn a_stage_entered_before_any_list_runs_nothing_and_the_first_list_still_runs_its_scripts() {
        let (mut world, a, stage, mut scripts, table) = with_stage();
        let listed = |ran: &[(String, u32, i32)]| ran.iter().filter(|r| r.2 == LOG_TYPE).count();
        assert_eq!(listed(&load_area(&mut world, stage, &mut scripts, &table)), 0);
        assert_eq!(listed(&load_area(&mut world, a, &mut scripts, &table)), 1);
    }
}
