//! The 2DA script commands' handlers (GetM2DARows, GetM2DARowIdFromRowIndex, GetHashedM2DAInt), each a slot of the
//! exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::tables::by_script;
use crate::world::objects::script_commands::HASHED_M2DA_NO_TABLE;
use std::sync::Arc;

impl Functions<'_> {
    // The data tables.
    // GetM2DARows 0x006549D0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_m2da_rows(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let table = m.pop_int()?;
        // GetM2DARows 11: the string is popped only for more than 1 argument (0x00654A46).
        let file = if args >= 2 { m.pop_string()? } else { Arc::from("") };
        let rows = by_script::rows(self.game.tables(), table, &file);
        m.push(Value::Int(rows.unwrap_or(0)));
        Ok(())
    }

    // GetM2DARowIdFromRowIndex (`ScriptCommand::GETM2DAROWIDFROMROWINDEX` 0x006543B0): the table (0x006543F1) and
    // the row's index (0x0065440D) popped, then the file name, which a call of 2 arguments has as the empty one
    // (`CMP argc,2 / JLE` at 0x0065441F, the default `Functions::call` puts under them). The table is found by
    // its number (FindTable 0x004DF580, 0x00654468), or for -1 by the name (FindTableByName 0x004E0590,
    // 0x0065447D), the host's `m2da_row_id`; its int getter by row index (slot +0x48, `CALL EDX` at 0x006544A0)
    // is asked the "ID" column (hash 0x66FBC936, paragon-formats' `gda::ID`). -1, the answer's
    // start (0x00654484), where there is no table (`JZ` at 0x00654488) or the getter writes none (no such row).
    // Left: the error codes, -639 for a failed pop (0x0065444F) and -638 for a failed push (0x006544C3): a
    // failed pop is the pop's `Err` here, the script's failure as the VM reports it, and `Machine::push` cannot
    // fail. The wide string's constructor and destructors (0x004C0D90, 0x004C0DB0) are the `Arc<str>`'s drop.
    pub(crate) fn get_m2da_row_id_from_row_index(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let table = m.pop_int()?;
        let index = m.pop_int()?;
        // GETM2DAROWIDFROMROWINDEX 0x006543B0: the file name is popped for more than 2 arguments alone (`0065441f CMP
        // argc,0x2 / JLE`), else it stays the empty name (constructed at 0x0065441A).
        let file = if args > 2 { m.pop_string()? } else { Arc::from("") };
        let id = by_script::row_id(self.game.tables(), table, index, &file);
        m.push(Value::Int(id.unwrap_or(-1)));
        Ok(())
    }

    // GetHashedM2DAInt 0x00654700: the table (0x0065472D), the column's hash (0x0065474C) and the row's ID
    // (0x00654760) popped, the table's getter asked (row, hash) (0x0065479A); 0, the answer's start (0x00654725),
    // where the table is `HASHED_M2DA_NO_TABLE` (asked of no table, `JZ` at 0x0065476F), not found (0x00654782)
    // or has no such cell.
    // Left: the exe reaches its tables through the store's global (0x00C1D090, 0x00654771), and FindTable
    // (0x004DF580) loads a worksheet on its first use; here the tables are the host's `Data`. The getter's own
    // answer is dropped (nothing reads EAX after 0x0065479A), as `unwrap_or` drops it here. The error codes,
    // -639 for a failed pop (0x00654736) and -638 for a failed push (0x006547AC): a failed pop is the pop's
    // `Err`, the script's failure as the VM reports it, and `Machine::push` cannot fail.
    pub(crate) fn get_hashed_m2da_int(&mut self, m: &mut Machine) -> Result<(), String> {
        let table = m.pop_int()?;
        let hash = m.pop_int()?;
        let row = m.pop_int()?;
        let v = (table != HASHED_M2DA_NO_TABLE)
            .then(|| by_script::int_hashed(self.game.tables(), table, hash, row))
            .flatten();
        m.push(Value::Int(v.unwrap_or(0)));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::locations::tests::{BENEATH, over, run_over};
    use crate::game::commands::Location;
    use crate::game::effects::TYPE_VISUAL_EFFECT;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        GET_HASHED_M2DA_INT, GET_M2DA_ROW_ID_FROM_ROW_INDEX, GET_M2DA_ROWS, GET_MELEE_RING_POSITION, GET_NAME,
        GET_PLOT_SUMMARY, GET_TEAM, GET_VISUAL_EFFECT_LOCATION, IS_IN_AOE, IS_IN_TRIGGER, IS_PERCEIVING, SET_NAME,
        SET_PLOT_GIVER, SET_TEAM_ID,
    };
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::objects::script_commands::{DOG_TAG, HASHED_M2DA_NO_TABLE, OBJECTS};
    use crate::world::state::engine_structures::EngineData;
    use crate::world::state::object::ObjectType;
    use std::cell::RefCell;
    use std::sync::Arc;

    fn text(s: &str) -> Value {
        Value::String(Arc::from(s))
    }

    /// `command` with `cells` (the first on top, as many arguments) above [`BENEATH`] in a world of its own, over
    /// `host` or no tables: whether it ran to its end, and the stack it leaves.
    fn over_host(host: Option<&dyn Data>, command: u16, cells: &[Value]) -> (bool, Vec<Value>) {
        let ran = run_over(&mut World::default(), command, cells.len() as u8, cells, host);
        (ran.ok(), ran.stack)
    }

    /// A host whose table 5 has 3 rows and whose table named "named" (number -1) has 8; no other. Each count asked is
    /// written down: (table, file).
    #[derive(Default)]
    struct Rows {
        asked: RefCell<Vec<(i32, String)>>,
    }

    impl Data for Rows {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
            self.asked.borrow_mut().push((table, file.to_owned()));
            match (table, file) {
                (5, _) => Some(3),
                (-1, "named") => Some(8),
                _ => None,
            }
        }
    }

    /// GETM2DAROWS 0x006549D0 pops the table (0x00654A21), then for more than 1 argument the file name (0x00654A53,
    /// `CMP argc,1 / JLE` at 0x00654A41); a call of 1 has the empty name. A failed pop of the name is the command's
    /// error (`JZ` at 0x00654A5A), no table asked and nothing pushed.
    #[test]
    fn get_m2da_rows_0x006549d0_pops_the_file_name_only_for_more_than_one() {
        let host = Rows::default();
        let one = over_host(Some(&host), GET_M2DA_ROWS, &[I(5)]);
        assert_eq!(one, (true, vec![I(BENEATH), I(3)]));
        let two = over_host(Some(&host), GET_M2DA_ROWS, &[I(5), text("file")]);
        assert_eq!(two, (true, vec![I(BENEATH), I(3)]));
        assert_eq!(*host.asked.borrow(), [(5, String::new()), (5, "file".to_owned())]);
        let host = Rows::default();
        let (answer, stack) = over_host(Some(&host), GET_M2DA_ROWS, &[I(-1), I(2)]);
        assert!(!answer);
        assert!(host.asked.borrow().is_empty());
        assert!(!stack.contains(&I(8)), "{stack:?}");
    }

    /// The table is popped first, an int (StackPopInteger at 0x00654A21): anything else there is the command's error
    /// (0x00654A37), no table asked and no count pushed.
    #[test]
    fn get_m2da_rows_0x006549d0_fails_without_an_int_table() {
        let host = Rows::default();
        let (answer, stack) = over_host(Some(&host), GET_M2DA_ROWS, &[text("5"), text("named")]);
        assert!(!answer);
        assert!(host.asked.borrow().is_empty());
        assert!(!stack.contains(&I(8)) && !stack.contains(&I(3)), "{stack:?}");
    }

    /// 0x00654A5C-0x00654A82: table -1 is found by the file name (FindTableByName 0x004E0590), any other number by its
    /// number (FindTable 0x004DF580), the name then unused. 0x00654A92, 0x00654A9D, 0x00654ABF: the table's row count
    /// is pushed, one int, the arguments gone and the value beneath kept; the command succeeds.
    #[test]
    fn get_m2da_rows_0x006549d0_pushes_the_row_count_of_minus_one_by_name_and_others_by_number() {
        let host = Rows::default();
        let named = over_host(Some(&host), GET_M2DA_ROWS, &[I(-1), text("named")]);
        assert_eq!(named, (true, vec![I(BENEATH), I(8)]));
        let numbered = over_host(Some(&host), GET_M2DA_ROWS, &[I(5), text("named")]);
        assert_eq!(numbered, (true, vec![I(BENEATH), I(3)]));
    }

    /// 0x00654A0B, 0x00654A89: the answer starts at 0, so no table (by number or name, or no tables at all, the
    /// table alone given) pushes 0.
    #[test]
    fn get_m2da_rows_0x006549d0_pushes_zero_for_no_table() {
        let host = Rows::default();
        let cases: [(Option<&Rows>, &[Value]); 3] = [
            (Some(&host), &[I(6), text("")]),
            (Some(&host), &[I(-1), text("other")]),
            (None, &[I(5)]),
        ];
        for (host, cells) in cases {
            let got = over_host(host.map(|h| h as &dyn Data), GET_M2DA_ROWS, cells);
            assert_eq!(got, (true, vec![I(BENEATH), I(0)]), "{cells:?}");
        }
    }

    /// A host whose table 5 has the rows of IDs 10, 20 and 30 and whose table named "named" (number -1) has 7 and 8; no
    /// other. Each row asked for is written down: (table, index, file).
    #[derive(Default)]
    struct RowIds {
        asked: RefCell<Vec<(i32, i32, String)>>,
    }

    impl Data for RowIds {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_row_id(&self, table: i32, index: i32, file: &str) -> Option<i32> {
            self.asked.borrow_mut().push((table, index, file.to_owned()));
            let rows: &[i32] = match (table, file) {
                (5, _) => &[10, 20, 30],
                (-1, "named") => &[7, 8],
                _ => return None,
            };
            rows.get(usize::try_from(index).ok()?).copied()
        }
    }

    /// GETM2DAROWIDFROMROWINDEX 0x006543B0 pops the table (0x006543F1), the row index (0x0065440D), then for more than
    /// 2 arguments the file name (0x00654439, `CMP argc,2 / JLE` at 0x0065441F); a call of 2 has the empty name. One
    /// int is pushed (0x006544AD), the value beneath kept. A failed pop of the index is the command's error
    /// (0x00654414), no table asked and nothing pushed.
    #[test]
    fn get_m2da_row_id_from_row_index_0x006543b0_pops_table_index_then_the_name_for_more_than_two() {
        let host = RowIds::default();
        let three = over_host(Some(&host), GET_M2DA_ROW_ID_FROM_ROW_INDEX, &[I(5), I(1), text("file")]);
        assert_eq!(three, (true, vec![I(BENEATH), I(20)]));
        let two = over_host(Some(&host), GET_M2DA_ROW_ID_FROM_ROW_INDEX, &[I(5), I(2)]);
        assert_eq!(two, (true, vec![I(BENEATH), I(30)]));
        assert_eq!(*host.asked.borrow(), [(5, 1, "file".to_owned()), (5, 2, String::new())]);
        let host = RowIds::default();
        let (answer, stack) = over_host(
            Some(&host),
            GET_M2DA_ROW_ID_FROM_ROW_INDEX,
            &[I(5), text("1"), text("file")],
        );
        assert!(!answer);
        assert!(host.asked.borrow().is_empty());
        assert!(!stack.contains(&I(20)), "{stack:?}");
    }

    /// The row's ID pushed, the table found by its number (FindTable 0x004DF580, 0x0065445A-0x00654468: the name then
    /// unused) or, for -1, the one named by the file (FindTableByName 0x004E0590, 0x0065446F-0x0065447D); the table's
    /// getter asked the "ID" column (hash 0x66FBC936) of the row at the index (0x0065448A-0x006544A0): index i, from 0,
    /// is the i-th row's ID. The answer starts at -1 (0x00654484) and no table skips the getter (0x00654488), so no
    /// table (by number or name, or no tables at all) pushes -1, as does an index before the first row or past the
    /// last.
    #[test]
    fn get_m2da_row_id_from_row_index_0x006543b0_pushes_the_id_of_the_row_at_the_index() {
        let host = RowIds::default();
        for (host, cells, id) in [
            (Some(&host), [I(5), I(0), text("named")], 10),
            (Some(&host), [I(5), I(0), text("other")], 10),
            (Some(&host), [I(5), I(1), text("")], 20),
            (Some(&host), [I(5), I(2), text("")], 30),
            (Some(&host), [I(-1), I(1), text("named")], 8),
            (Some(&host), [I(6), I(0), text("")], -1),
            (Some(&host), [I(-1), I(0), text("other")], -1),
            (Some(&host), [I(5), I(-1), text("")], -1),
            (Some(&host), [I(5), I(3), text("")], -1),
            (Some(&host), [I(5), I(100), text("")], -1),
            (None, [I(5), I(0), text("")], -1),
        ] {
            let got = over_host(host.map(|h| h as &dyn Data), GET_M2DA_ROW_ID_FROM_ROW_INDEX, &cells);
            assert_eq!(got, (true, vec![I(BENEATH), I(id)]), "{cells:?}");
        }
    }

    /// SetPlotGiver(`o`, `flag`) run by the hero above [`BENEATH`]: the stack it leaves, none where it failed.
    fn set_plot_giver(w: &mut World, o: u32, flag: i32) -> Option<Vec<Value>> {
        over(w, SET_PLOT_GIVER, 2, &[O(o), I(flag)])
    }

    fn plot_giver(w: &World, o: u32) -> bool {
        w.standing(o).unwrap().map_marker.plot_giver
    }

    /// 0x00663EE5 `SETNZ CL`: any non-zero flag, 2 or negative too, is stored as 1 (0x0074E6B0 writes the byte), a flag
    /// 0 on a plot giver clears it (0x0074E6A8..0x0074E6B0): a creature's, and a placeable's, whose slot 0x188 is
    /// `CCPlaceable::ForScript_SetPlotGiver` (0x0074E6A0), its +0x25A set as a creature's. The handler answers 0 and
    /// pushes nothing (0x00663EED).
    #[test]
    fn set_plot_giver_0x00663e90_stores_whether_the_flag_is_not_0() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            for v in [1, 0, 2, 0, -5, 3, 0] {
                assert_eq!(set_plot_giver(&mut w, o, v), Some(vec![I(BENEATH)]));
                assert_eq!(plot_giver(&w, o), v != 0, "{o} {v}");
            }
        }
    }

    /// 0x00663ED6: `GetObjectById` (0x005D5BE0) null for an area, the module, the party and an id no object has skips
    /// the slot and answers 0: the script goes on, no flag set; and only a creature and a placeable carry +0x25A
    /// (dev/ledger_notes.csv, 0x006f20a9): a waypoint, a store, an item and a trigger get no flag.
    #[test]
    fn set_plot_giver_0x00663e90_sets_no_flag_on_anything_else() {
        let (mut w, area) = world();
        let mut others = vec![area, w.module(), w.party()];
        for kind in [
            ObjectType::Waypoint,
            ObjectType::Store,
            ObjectType::Item,
            ObjectType::Trigger,
        ] {
            others.push(w.add(kind, "o", "o", area, Vec3::ZERO));
        }
        for o in others {
            assert_eq!(set_plot_giver(&mut w, o, 1), Some(vec![I(BENEATH)]), "{o}");
            assert!(!plot_giver(&w, o), "{o}");
        }
        for o in [OBJECT_INVALID, 987_654] {
            assert_eq!(set_plot_giver(&mut w, o, 1), Some(vec![I(BENEATH)]), "{o}");
        }
    }

    /// 0x00663E9D then 0x00663EBC: the object is popped first, then the integer; either pop failing is the error
    /// 0xFFFFFD81 (0x00663EA6), so the arguments the other way round fail the call and set nothing.
    #[test]
    fn set_plot_giver_0x00663e90_pops_the_object_then_the_integer() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(over(&mut w, SET_PLOT_GIVER, 2, &[I(1), O(c)]).is_none());
        assert!(!plot_giver(&w, c));
    }

    /// A host of two plots, each found by its GUID or its resref exactly (`PlotManager::FindPlot` 0x0075E850): "GUIDX"
    /// (plt_x) whose flag 1's journal text is strref 10, holding `text`, flag 2 with no text and flag 3 a strref the
    /// table lacks; and "GUIDY" (plt_y) whose flag 1's text, strref 20, is "<summary>y</summary>".
    struct Plots {
        text: String,
    }

    impl Data for Plots {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn string(&self, id: i32) -> Option<String> {
            match id {
                10 => Some(self.text.clone()),
                20 => Some("<summary>y</summary>".into()),
                _ => None,
            }
        }
    }

    /// The two plots GetPlotSummary is asked of: plt_x (flag 1 text 10, flag 2 none, flag 3 text 99) and plt_y (flag 1
    /// text 20).
    fn summary_plots() -> [crate::world::plots::plot::PlotData; 2] {
        let flag = |id: i32, journal: u32| crate::world::plots::plot::PlotFlagData {
            id,
            journal,
            ..Default::default()
        };
        let plot = |guid: &str, resref: &str, flags| crate::world::plots::plot::PlotData {
            guid: guid.into(),
            resref: resref.into(),
            flags,
            ..Default::default()
        };
        [
            plot("GUIDX", "plt_x", vec![flag(1, 10), flag(2, u32::MAX), flag(3, 99)]),
            plot("GUIDY", "plt_y", vec![flag(1, 20)]),
        ]
    }

    /// GetPlotSummary(`cells`) run by the hero above [`BENEATH`], flag 10's text `text`: whether the run succeeded, and
    /// the stack it leaves.
    fn get_plot_summary_run(text: &str, cells: &[Value]) -> (bool, Vec<Value>) {
        let (mut w, _) = world();
        crate::test_support::enter_plots(&mut w, summary_plots());
        let host = Plots { text: text.into() };
        let ran = run_over(&mut w, GET_PLOT_SUMMARY, 2, cells, Some(&host));
        (ran.ok(), ran.stack)
    }

    /// GetPlotSummary of plt_x's flag 1 whose text is `text`: the string it answers.
    fn plot_summary_of(text: &str) -> String {
        match &get_plot_summary_run(text, &[self::text("plt_x"), I(1)]) {
            (true, stack) => match &stack[..] {
                [I(BENEATH), Value::String(s)] => s.to_string(),
                other => panic!("{other:?}"),
            },
            failed => panic!("{failed:?}"),
        }
    }

    /// The text cut from between the first tags.
    #[test]
    fn get_plot_summary_0x006640b0_answers_the_text_between_the_first_tags() {
        for (text, want) in [
            // 0x0066425F: substr from the open tag's end (open + 9, the size at 0x00C34B78) for close - (open + 9)
            // units.
            ("Intro <summary>The gist.</summary> more", "The gist."),
            // 0x00664246 and 0x0066424A: either tag missing pushes L"" (0x006642C3).
            ("no tags", ""),
            ("<summary>unclosed", ""),
            ("unopened</summary>", ""),
            ("", ""),
            // 0x00664256: a close tag before the open one wraps the unsigned count, which substr clamps: the rest after
            // the open tag.
            ("a</summary> x <summary>abc", "abc"),
            // 0x00664256: the tags back to back give a count of 0.
            ("x<summary></summary>y", ""),
            // 0x0066422A and 0x0066423C: `std::wstring::find` from position 0 gives each tag's first place, and the
            // substr at 0x0066425F cuts between those two, so the answer is the text inside the first pair.
            ("<summary>one</summary><summary>two</summary>", "one"),
            ("<summary>a<summary>b</summary>", "a<summary>b"),
            // `std::wstring::find` and `substr` (0x004C0F70, 0x004C3250) count UTF-16 units: text outside ASCII, before
            // and inside the tags, is cut at the tags all the same.
            ("Ära 😀 <summary>Zwölf 😀 Ölfässer</summary> é", "Zwölf 😀 Ölfässer"),
        ] {
            assert_eq!(plot_summary_of(text), want, "{text:?}");
        }
    }

    /// 0x0075F520 leaves the default LocString, and `LocString::GetText` (0x004D1EB0) gives "": no plot, no such flag,
    /// a flag with no journal text, or a strref the table lacks answers "".
    #[test]
    fn get_plot_summary_0x006640b0_no_text_answers_empty() {
        for (plot, flag) in [("plt_none", 1), ("plt_x", 4), ("plt_x", 2), ("plt_x", 3)] {
            let got = get_plot_summary_run("<summary>s</summary>", &[text(plot), I(flag)]);
            assert_eq!(got, (true, vec![I(BENEATH), text("")]), "{plot} {flag}");
        }
    }

    /// `FindPlot` (0x0075E850): the plot is found by its GUID or its resref, and the flag's text is that plot's own.
    #[test]
    fn get_plot_summary_0x006640b0_finds_the_plot_by_guid_or_resref() {
        for (plot, want) in [("GUIDX", "x"), ("plt_x", "x"), ("GUIDY", "y"), ("plt_y", "y")] {
            let got = get_plot_summary_run("<summary>x</summary>", &[text(plot), I(1)]);
            assert_eq!(got, (true, vec![I(BENEATH), text(want)]), "{plot}");
        }
    }

    /// 0x00664100 then 0x00664132: the plot string is popped first, then the flag; one string pushed. An int on top
    /// fails the string pop and the call (0xFFFFFD81 at 0x0066411D).
    #[test]
    fn get_plot_summary_0x006640b0_pops_the_plot_then_the_flag_and_pushes_one_string() {
        let got = get_plot_summary_run("<summary>s</summary>", &[text("plt_x"), I(1)]);
        assert_eq!(got, (true, vec![I(BENEATH), text("s")]));
        assert!(!get_plot_summary_run("<summary>s</summary>", &[I(1), text("plt_x")]).0);
    }

    /// A visual effect (type 4) held by `objects` with `vectors`, as its handle.
    fn visual_effect(kind: i32, objects: Vec<u32>, vectors: Vec<Vec3>) -> Value {
        let id = EngineData::Effect(crate::game::effects::EffectData {
            kind,
            script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                objects,
                vectors,
                ..crate::game::data_arrays::Lists::default()
            }),
            ..crate::game::effects::EffectData::default()
        });
        Value::Engine(Engine::new(crate::game::effects::EFFECT, id))
    }

    /// The location GetVisualEffectLocation answers for `effect`, one location pushed (0x006647D8) above the stack
    /// kept.
    fn visual_effect_location(w: &mut World, effect: Value) -> Location {
        match over(w, GET_VISUAL_EFFECT_LOCATION, 1, &[effect]).as_deref() {
            Some([I(BENEATH), cell]) => super::super::locations::tests::held(cell),
            other => panic!("{other:?}"),
        }
    }

    /// 0x006647AD to 0x006647CC: an object's +0x120, +0x130 as it is (a tilt kept) and its area +0x254.
    #[test]
    fn get_visual_effect_location_0x006646b0_an_objects_place_area_and_raw_orientation() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        w.place_mut(c).unwrap().orientation = Vec3::new(0.0, 0.6, 0.8);
        let l = visual_effect_location(&mut w, visual_effect(TYPE_VISUAL_EFFECT, vec![c], vec![]));
        assert_eq!(
            (l.area, l.position, l.orientation),
            (area, Vec3::new(1.0, 2.0, 3.0), Some(Vec3::new(0.0, 0.6, 0.8)))
        );
    }

    /// 0x00664766 to 0x00664786: an area holder gives the area, vector 0 as the position and vector 1 as the
    /// orientation; a vector the effect lacks is (0, 0, 0) (`GetVector` 0x00A59F10), the area still given.
    #[test]
    fn get_visual_effect_location_0x006646b0_an_area_gives_the_effects_vectors() {
        let (mut w, area) = world();
        let (at, facing) = (Vec3::new(3.0, 4.0, 5.0), Vec3::new(0.0, 0.6, 0.8));
        for (vectors, want) in [(vec![at, facing], facing), (vec![at], Vec3::ZERO)] {
            let l = visual_effect_location(&mut w, visual_effect(TYPE_VISUAL_EFFECT, vec![area], vectors));
            assert_eq!((l.area, l.position, l.orientation), (area, at, Some(want)));
        }
    }

    /// The default location (0x007ABD00) where no place is found.
    #[test]
    fn get_visual_effect_location_0x006646b0_is_the_default_where_no_place_is_found() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        let two = vec![Vec3::new(1.0, 1.0, 1.0); 2];
        let mut effects = vec![
            // 0x0066479E: a holder no longer there.
            visual_effect(TYPE_VISUAL_EFFECT, vec![987_654], vec![Vec3::new(1.0, 1.0, 1.0)]),
            // 0x006647AB: AsCCObject (slot 0x18) is null for the module and the party.
            visual_effect(TYPE_VISUAL_EFFECT, vec![w.module()], two.clone()),
            visual_effect(TYPE_VISUAL_EFFECT, vec![w.party()], two),
            // 0x00664751 then 0x0066479E: an effect with no object 0 finds no holder.
            visual_effect(TYPE_VISUAL_EFFECT, vec![], vec![]),
        ];
        // 0x00664749: an effect of any type but 4.
        effects.extend([0, 1, 3, 5, 1013].map(|kind| visual_effect(kind, vec![c], vec![])));
        for e in effects {
            assert_eq!(visual_effect_location(&mut w, e.clone()), Location::empty(), "{e:?}");
        }
    }

    /// 0x006647C1 `TEST ESI, ESI`: only an area id of 0 is refused, so an object in no area (+0x254 = -1, 0x00697079)
    /// still gives its position and orientation, the area OBJECT_INVALID.
    #[test]
    fn get_visual_effect_location_0x006646b0_an_object_in_no_area_keeps_its_place() {
        let (mut w, _) = world();
        let o = w.add(
            ObjectType::Placeable,
            "p",
            "p",
            OBJECT_INVALID,
            Vec3::new(4.0, 5.0, 6.0),
        );
        w.place_mut(o).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
        let l = visual_effect_location(&mut w, visual_effect(TYPE_VISUAL_EFFECT, vec![o], vec![]));
        assert_eq!(
            (l.area, l.position, l.orientation),
            (OBJECT_INVALID, Vec3::new(4.0, 5.0, 6.0), Some(Vec3::new(0.0, 1.0, 0.0)))
        );
    }

    /// 0x00664717 and 0x006647D8: the effect is popped and one location pushed, the stack below kept (every test
    /// above); anything else on top fails the pop and the call (0x0066471E).
    #[test]
    fn get_visual_effect_location_0x006646b0_fails_without_an_effect() {
        let (mut w, _) = world();
        assert!(over(&mut w, GET_VISUAL_EFFECT_LOCATION, 1, &[I(1)]).is_none());
    }

    /// SetName (0x0066BA00): its call, the object then the name as the script gives them (StackPopObject at 0x0066BA53,
    /// StackPopString at 0x0066BA7A).
    fn set_name(w: &mut World, o: u32, name: &str) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, SET_NAME, &[O(o), text(name)])
    }

    /// The object's name as SetName left it (`LocString::SetText` 0x004D1BB0, its plain text).
    fn name_of(w: &World, o: u32) -> Option<&str> {
        w.get(o).and_then(|o| o.name.text.as_deref())
    }

    /// 0x0066BA53 then 0x0066BA7A: the object first, the name second; the name becomes the object's plain text
    /// (`LocString::SetText` at 0x0066BAF4), which GetName answers. The handler answers 0 with nothing pushed
    /// (0x0066BB0F).
    #[test]
    fn set_name_0x0066ba00_pops_the_object_then_the_name_and_names_it() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(set_name(&mut w, c, "Alistair"), []);
        assert_eq!(name_of(&w, c), Some("Alistair"));
        let hero = w.hero();
        assert_eq!(call(&mut w, hero, GET_NAME, &[O(c)]), [text("Alistair")]);
        set_name(&mut w, c, "Loghain");
        assert_eq!(name_of(&w, c), Some("Loghain"));
    }

    /// `GetObjectById` (0x005D5BE0, at 0x0066BAA2) answers null for an area, the module, the party and an id of
    /// nothing: the `JZ` at 0x0066BAAB names none of them, an area tagged as the dog not giving the party its dog's
    /// name either.
    #[test]
    fn set_name_0x0066ba00_names_no_area_module_party_or_missing_id() {
        let (mut w, _) = world();
        let tagged_area = w.add(ObjectType::Area, DOG_TAG, DOG_TAG, w.module(), Vec3::ZERO);
        for o in [tagged_area, w.module(), w.party()] {
            set_name(&mut w, o, "Barkspawn");
            assert_eq!(name_of(&w, o), None, "{o}");
        }
        set_name(&mut w, 0x7FFF_0000, "Barkspawn");
        assert_eq!(w.party_state().names.dog, "");
    }

    /// 0x0066BAB8: the tag compared, with case, against "gen00fl_dog" (0x00B05EF8); equal, the party's dog name
    /// (+0x48C) is the name too (0x0066BADB), and the object is named all the same (0x0066BAF4).
    #[test]
    fn set_name_0x0066ba00_the_dog_names_the_party_dog_and_itself() {
        let (mut w, area) = world();
        let dog = w.add(ObjectType::Creature, DOG_TAG, "c", area, Vec3::ZERO);
        set_name(&mut w, dog, "Barkspawn");
        assert_eq!(w.party_state().names.dog, "Barkspawn");
        assert_eq!(name_of(&w, dog), Some("Barkspawn"));
    }

    /// 0x0066BABF: any other tag, one differing only in case too, skips the party: its dog name is kept, the object
    /// named.
    #[test]
    fn set_name_0x0066ba00_another_tag_leaves_the_party_dog_name() {
        let (mut w, area) = world();
        w.party_state_mut().names.dog = "Hound".into();
        let other = creature(&mut w, area, 0, Vec3::ZERO);
        let upper = w.add(ObjectType::Creature, "GEN00FL_DOG", "c", area, Vec3::ZERO);
        for o in [other, upper] {
            set_name(&mut w, o, "Rex");
            assert_eq!(name_of(&w, o), Some("Rex"));
        }
        assert_eq!(w.party_state().names.dog, "Hound");
    }

    /// A host whose appearance table gives every row the `MeleeRingOffset` `.0` and lacks every other column and table.
    struct RingOffset(f32);

    impl Data for RingOffset {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, column: &str, _: i32, _: &str) -> Option<f32> {
            (column == "MeleeRingOffset").then_some(self.0)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// GetMeleeRingPosition (0x0066CAC0) of `o` and `ring`, the object then the index as the script gives them
    /// (StackPopObject at 0x0066CADC, StackPopInteger at 0x0066CB03), over `host`: the stack it leaves, one vector
    /// (StackPushVector at 0x0066CB7D on both paths) above [`BENEATH`].
    fn ring_position(w: &mut World, o: u32, ring: i32, host: Option<&dyn Data>) -> Vec<Value> {
        let ran = run_over(w, GET_MELEE_RING_POSITION, 2, &[O(o), I(ring)], host);
        assert!(ran.ok(), "{:?}", ran.result);
        ran.stack
    }

    fn floats(v: Vec3) -> Vec<Value> {
        vec![I(BENEATH), F(v.x), F(v.y), F(v.z)]
    }

    /// 0x0066CADC then 0x0066CB03: the object is the cell on top, the index under it; the creature's ring 0 is
    /// answered.
    #[test]
    fn get_melee_ring_position_0x0066cac0_pops_the_object_then_the_index() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        // The rings its load builds (`CreateMeleeRings` 0x006AC2A0): the read builds none.
        crate::game::combat::melee_ring::create_melee_rings(&mut w, &crate::game::NoTables, c);
        assert_eq!(ring_position(&mut w, c, 0, None), floats(Vec3::new(1.0, 2.0, 3.0)));
    }

    /// `MeleeRings::At` (0x007CCC30, at 0x0066CB4F): ring 0's centre, its position plus its offset (the clamped
    /// `MeleeRingOffset` times the share at 0x00B0F500) along its orientation.
    #[test]
    fn get_melee_ring_position_0x0066cac0_answers_the_rings_centre() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        w.place_mut(c).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
        let host = RingOffset(0.5);
        // The rings its load builds (`CreateMeleeRings` 0x006AC2A0) over the appearance's offset: the read builds none.
        crate::game::combat::melee_ring::create_melee_rings(&mut w, &host, c);
        let offset = 0.5 * crate::game::combat::melee_ring::OFFSET_SHARE;
        assert_eq!(
            ring_position(&mut w, c, 0, Some(&host)),
            floats(Vec3::new(1.0, 2.0 + offset, 3.0))
        );
    }

    /// 0x0066CB54..0x0066CB61 read the ring's stored centre (its +0..+8), which only `UpdateMeleeRingCentre`
    /// (0x006A3060) writes: a creature moved since keeps the centre last made, until it is made again.
    #[test]
    fn get_melee_ring_position_0x0066cac0_answers_the_centre_last_made() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        crate::game::combat::melee_ring::create_melee_rings(&mut w, &crate::game::NoTables, c);
        w.place_mut(c).unwrap().position = Vec3::new(7.0, 8.0, 9.0);
        assert_eq!(ring_position(&mut w, c, 0, None), floats(Vec3::new(1.0, 2.0, 3.0)));
        crate::game::combat::melee_ring::update_melee_ring_centre(&mut w, c);
        assert_eq!(ring_position(&mut w, c, 0, None), floats(Vec3::new(7.0, 8.0, 9.0)));
    }

    /// The `JNC` at 0x0066CB4C: an index not below the ring count, compared unsigned, gives (0, 0, 0); -1 too.
    #[test]
    fn get_melee_ring_position_0x0066cac0_an_index_past_the_rings_is_zero() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        for ring in [1, 2, 5, -1, i32::MIN] {
            assert_eq!(ring_position(&mut w, c, ring, None), floats(Vec3::ZERO), "{ring}");
        }
    }

    /// `GetCreatureById` (0x005D58C0) null, the `JZ` at 0x0066CB2C: a placeable, an area, the module, the party and an
    /// id of nothing give (0, 0, 0).
    #[test]
    fn get_melee_ring_position_0x0066cac0_anything_not_a_creature_is_zero() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(4.0, 5.0, 6.0));
        for o in [p, area, w.module(), w.party(), 0x7FFF_0000, OBJECT_INVALID] {
            assert_eq!(ring_position(&mut w, o, 0, None), floats(Vec3::ZERO), "{o}");
        }
    }

    /// IsInTrigger (`ScriptCommand::INTRIGGER` 0x0066DA90) of `o` and `trigger`, the object then the trigger as the
    /// script gives them (StackPopObject at 0x0066DA9D, then at 0x0066DABC): the int it pushes (StackPushInteger at
    /// 0x0066DAF9, one int on both paths).
    fn in_trigger(w: &mut World, o: u32, trigger: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, IS_IN_TRIGGER, &[O(o), O(trigger)])
    }

    /// 0x0066DA9D then 0x0066DABC: the object is the cell on top, the trigger under it; asked the other way round, the
    /// trigger is no creature and answers 0.
    #[test]
    fn is_in_trigger_0x0066da90_pops_the_object_then_the_trigger() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.creature_data_mut(c).regions.push(t);
        assert_eq!(in_trigger(&mut w, c, t), [I(1)]);
        assert_eq!(in_trigger(&mut w, t, c), [I(0)]);
    }

    /// `Core::VectorContains` (0x008663A0, at 0x0066DAEA) over the creature's +0xBA8 as it stands: 0 before the trigger
    /// is listed, 1 while it is, 0 once it is taken out.
    #[test]
    fn is_in_trigger_0x0066da90_answers_the_creatures_trigger_list() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        let other = w.add(ObjectType::Trigger, "u", "u", area, Vec3::ZERO);
        assert_eq!(in_trigger(&mut w, c, t), [I(0)]);
        w.creature_data_mut(c).regions.extend([other, t]);
        assert_eq!(in_trigger(&mut w, c, t), [I(1)]);
        w.creature_data_mut(c).regions.retain(|&r| r != t);
        assert_eq!(in_trigger(&mut w, c, t), [I(0)]);
        assert_eq!(in_trigger(&mut w, c, other), [I(1)]);
    }

    /// The id is not looked up (no `GetObjectById` of it): an area of effect listed answers 1 as a trigger does, an id
    /// of nothing listed answers 1 too, and one not listed 0.
    #[test]
    fn is_in_trigger_0x0066da90_any_listed_id_is_in() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let aoe = w.add(ObjectType::AreaOfEffect, "a", "a", area, Vec3::ZERO);
        let gone = 0x7FFF_0000;
        w.creature_data_mut(c).regions.extend([aoe, gone]);
        assert_eq!(in_trigger(&mut w, c, aoe), [I(1)]);
        assert_eq!(in_trigger(&mut w, c, gone), [I(1)]);
        assert_eq!(in_trigger(&mut w, c, 0x7FFF_0001), [I(0)]);
    }

    /// `GetCreatureById` (0x005D58C0) null, the `JZ` at 0x0066DAD9: a placeable, a trigger, an area, the module, the
    /// party and an id of nothing answer 0, whatever they hold.
    #[test]
    fn is_in_trigger_0x0066da90_anything_not_a_creature_is_in_none() {
        let (mut w, area) = world();
        let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [p, t, area, w.module(), w.party(), 0x7FFF_0000, OBJECT_INVALID] {
            assert_eq!(in_trigger(&mut w, o, t), [I(0)], "{o}");
        }
    }

    /// `ScriptCommand::IsPerceivingOrInAOE` (0x0066E040) as `command` (IsPerceiving or IsInAOE) of `o` and `other`, the
    /// creature then the other id as the script gives them (StackPopObject at 0x0066E051, then at 0x0066E071): the int
    /// it pushes (StackPushInteger at 0x0066E0C4 on every path).
    fn perceiving_or_in_aoe(w: &mut World, command: u16, o: u32, other: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, command, &[O(o), O(other)])
    }

    /// The two commands the handler serves: the one 0xAA names (the `CMP` at 0x0066E08E) and IsInAOE.
    const PERCEIVING_OR_IN_AOE: [u16; 2] = [IS_PERCEIVING, IS_IN_AOE];

    /// 0x0066E051 then 0x0066E071: the creature is the cell on top, the other id under it; asked the other way round,
    /// the other creature's own (empty) lists are read.
    #[test]
    fn is_perceiving_or_in_aoe_0x0066e040_pops_the_creature_then_the_other() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        w.creature_data_mut(c).perception.insert(b);
        w.creature_data_mut(c).regions.push(b);
        for command in PERCEIVING_OR_IN_AOE {
            assert_eq!(perceiving_or_in_aoe(&mut w, command, c, b), [I(1)], "{command}");
            assert_eq!(perceiving_or_in_aoe(&mut w, command, b, c), [I(0)], "{command}");
        }
    }

    /// IsPerceiving (0xAA): `std::set::Contains` (0x008704D0, at 0x0066E0AB) over the creature's perceived set (+0xC18)
    /// as it stands: 0 before the other is in it, 1 while it is, 0 once it is out. The other id is looked up in the set
    /// alone (no `GetCreatureById` of it): an id listed answers 1 though it is a placeable or names nothing.
    #[test]
    fn is_perceiving_or_in_aoe_0x0066e040_is_perceiving_reads_the_perceived_set() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        let d = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let gone = 0x7FFF_0000;
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, b), [I(0)]);
        w.creature_data_mut(c).perception.extend([b, d, p, gone]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, b), [I(1)]);
        w.creature_data_mut(c).perception.remove(b);
        for (other, answer) in [(b, 0), (d, 1), (p, 1), (gone, 1), (0x7FFF_0001, 0)] {
            assert_eq!(
                perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, other),
                [I(answer)],
                "{other}"
            );
        }
    }

    /// The `JNZ` at 0x0066E09A: IsInAOE reads the trigger and area-of-effect list (+0xBA8, `IsInsideTriggerOrAOE`
    /// 0x006AE2B0), IsPerceiving the perceived set; an id in one list only is in for its own command alone.
    #[test]
    fn is_perceiving_or_in_aoe_0x0066e040_each_command_reads_its_own_list() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let aoe = w.add(ObjectType::AreaOfEffect, "a", "a", area, Vec3::ZERO);
        let seen = creature(&mut w, area, 0, Vec3::ZERO);
        w.creature_data_mut(c).regions.push(aoe);
        w.creature_data_mut(c).perception.insert(seen);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, aoe), [I(1)]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, aoe), [I(0)]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, seen), [I(1)]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, seen), [I(0)]);
    }

    /// IsInAOE (the `JNZ` at 0x0066E09A into `IsInsideTriggerOrAOE` 0x006AE2B0): the creature's +0xBA8 list as it
    /// stands, 0 before the id is in it, 1 while it is, 0 once it is out; the id is not looked up, so one naming
    /// nothing is in too.
    #[test]
    fn is_perceiving_or_in_aoe_0x0066e040_is_in_aoe_reads_the_trigger_and_aoe_list() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let aoe = w.add(ObjectType::AreaOfEffect, "a", "a", area, Vec3::ZERO);
        let nothing = 0x7FFF_0000;
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, aoe), [I(0)]);
        w.creature_data_mut(c).regions.extend([aoe, nothing]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, aoe), [I(1)]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, nothing), [I(1)]);
        w.creature_data_mut(c).regions.retain(|&x| x != aoe);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, aoe), [I(0)]);
    }

    /// `GetCreatureById` (0x005D58C0) null, the `JZ` at 0x0066E08C: for either command a placeable, an area, the
    /// module, the party and an id of nothing answer 0, whatever their lists hold.
    #[test]
    fn is_perceiving_or_in_aoe_0x0066e040_anything_not_a_creature_answers_0() {
        let (mut w, area) = world();
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for command in PERCEIVING_OR_IN_AOE {
            for o in [p, area, w.module(), w.party(), 0x7FFF_0000, OBJECT_INVALID] {
                assert_eq!(perceiving_or_in_aoe(&mut w, command, o, b), [I(0)], "{command} {o}");
            }
        }
    }

    /// `o` joins `team` as a script does it (SetTeamID 0x0065BC30: `RemoveObjectFromTeam` 0x00687A50, then
    /// `AddObjectToTeam` 0x00687980 at the list's back).
    fn join_team(w: &mut World, o: u32, team: i32) {
        let hero = w.hero();
        call(w, hero, SET_TEAM_ID, &[O(o), I(team)]);
    }

    /// `CCArea::GetTeam` (0x0066E3D0) as GETTEAM (0x0066E570) reaches it, over the current area: the members of `team`
    /// of the type `kind` (an `OBJECT_TYPE_*` bit), in the list's order.
    fn team_members(w: &mut World, team: i32, kind: ObjectType) -> Vec<u32> {
        let hero = w.hero();
        match call(w, hero, GET_TEAM, &[I(team), I(kind.bit())]).as_slice() {
            [Value::Array(_, members)] => members
                .to_vec()
                .iter()
                .map(|v| match v {
                    O(o) => *o,
                    v => panic!("a member that is no object: {v:?}"),
                })
                .collect(),
            other => panic!("GetTeam answers one array, not {other:?}"),
        }
    }

    /// `MapFindValue` (0x005D0AB0) finds the team's vector, which `AddObjectToTeam` (0x00687980) fills at the back
    /// (`push_back` at 0x00687A2A): the members in the order they joined, not their ids'; `CCArea::GetTeam`
    /// (0x0066E3D0, called at 0x0066E646) answers that order, copied as it is (0x0066E66E).
    #[test]
    fn get_team_0x0066e3d0_lists_the_members_in_join_order() {
        let (mut w, area) = world();
        let [a, b, c] = [0, 1, 2].map(|_| creature(&mut w, area, 0, Vec3::ZERO));
        for o in [c, a, b] {
            join_team(&mut w, o, 7);
        }
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [c, a, b]);
    }

    /// `GetTeamMapForType` (0x006863C0): one map per object type, the one for the object's type byte (+0x14, MOVZX at
    /// 0x006879B4) in `AddObjectToTeam` (0x00687980), so the same team number of another type is another list.
    #[test]
    fn get_team_0x0066e3d0_keeps_each_types_teams_apart() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        join_team(&mut w, p, 7);
        join_team(&mut w, c, 7);
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [c]);
        assert_eq!(team_members(&mut w, 7, ObjectType::Placeable), [p]);
    }

    /// `MapFindValue`'s miss (0x005D0B04, the map's own default slot): a team no object joined is the empty list, team
    /// -1 too, which `CCArea::AddObjectToTeam` (0x00687980) never keeps: it returns at once for -1 (`CMP EBP, -1; JZ`
    /// at 0x006879AB), the object on no list, -1's or another team's. Any other team with no list yet gets a new empty
    /// vector (0x006879D2 to 0x00687A12) before the push, so its first member is its only one.
    #[test]
    fn get_team_0x0066e3d0_a_team_nobody_joined_is_empty() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let d = creature(&mut w, area, 0, Vec3::ZERO);
        join_team(&mut w, c, 7);
        join_team(&mut w, d, -1);
        assert!(team_members(&mut w, 9, ObjectType::Creature).is_empty());
        assert!(team_members(&mut w, -1, ObjectType::Creature).is_empty());
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [c]);
    }

    /// `RemoveObjectFromTeam` (0x00687A50): a member that leaves is out of the list; joining again puts it at the back.
    #[test]
    fn get_team_0x0066e3d0_a_member_that_leaves_is_out_and_rejoins_last() {
        let (mut w, area) = world();
        let [a, b, c] = [0, 1, 2].map(|_| creature(&mut w, area, 0, Vec3::ZERO));
        for o in [a, b, c] {
            join_team(&mut w, o, 7);
        }
        join_team(&mut w, a, 3);
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [b, c]);
        assert_eq!(team_members(&mut w, 3, ObjectType::Creature), [a]);
        join_team(&mut w, a, 7);
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [b, c, a]);
        assert!(team_members(&mut w, 3, ObjectType::Creature).is_empty());
    }

    /// The maps are the area's own (+0x218): a member of the same team and type in another area is not in this area's
    /// list.
    #[test]
    fn get_team_0x0066e3d0_reads_only_the_area_asked() {
        let (mut w, area) = world();
        let other_area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let here = creature(&mut w, area, 0, Vec3::ZERO);
        let there = creature(&mut w, other_area, 0, Vec3::ZERO);
        join_team(&mut w, there, 7);
        join_team(&mut w, here, 7);
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [here]);
    }

    /// `CCArea::AddObjectToTeam` (0x00687980) works on the area it is called on. `CCObject::SetLocation` (0x00696F90)
    /// calls it on the new area (0x0069703B) after `RemoveFromArea` (0x00697060) has removed the object from the old
    /// area's team (0x00697083): an object moved in joins this area's team behind the members already there.
    #[test]
    fn add_object_to_team_0x00687980_set_location_joins_the_new_areas_team_last() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let here = creature(&mut w, area, 0, Vec3::ZERO);
        let mover = creature(&mut w, other, 0, Vec3::ZERO);
        join_team(&mut w, mover, 4);
        join_team(&mut w, here, 4);
        assert_eq!(team_members(&mut w, 4, ObjectType::Creature), [here]);
        crate::game::commands::script_commands::class_set_location(
            &mut crate::scripting::delivery::functions(&mut w).game,
            mover,
            area,
            Vec3::ZERO,
            crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
        );
        assert_eq!(team_members(&mut w, 4, ObjectType::Creature), [here, mover]);
    }

    /// GETTEAM (0x0066E570) run by the hero with `args` arguments over `cells` (the first on top) above [`BENEATH`]:
    /// the stack it leaves, none where the run failed. One object array is pushed on every path, the empty one where
    /// nothing is found (0x0066E6A3, 0x0066E6BD).
    fn get_team(w: &mut World, cells: &[Value], args: u8) -> Option<Vec<Value>> {
        over(w, GET_TEAM, args, cells)
    }

    /// The array of `ids` as GETTEAM pushes it, above [`BENEATH`].
    fn objects(ids: &[u32]) -> Option<Vec<Value>> {
        Some(vec![
            I(BENEATH),
            Value::array(OBJECTS, ids.iter().map(|&o| O(o)).collect()),
        ])
    }

    /// 0x0066E5C9-0x0066E5D6: with one argument only the team is popped, the type staying the creature's (6,
    /// 0x0066E5CE): the cell beneath stays and a placeable of the team is not listed.
    #[test]
    fn get_team_0x0066e570_one_argument_pops_the_team_alone_and_lists_creatures() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        join_team(&mut w, p, 7);
        join_team(&mut w, c, 7);
        let got = get_team(&mut w, &[I(7), I(99)], 1).unwrap();
        let mut want = objects(&[c]).unwrap();
        want.insert(1, I(99));
        assert_eq!(got, want);
    }

    /// 0x0066E5EC-0x0066E610: a popped mask becomes the type truncate(ln(mask) / ln(2)) + 1, its highest set bit's, so
    /// a mask with a lower bit added asks for the same type as its highest bit alone.
    #[test]
    fn get_team_0x0066e570_a_combined_mask_asks_for_its_highest_type() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        join_team(&mut w, c, 7);
        join_team(&mut w, p, 7);
        let (creature_bit, placeable_bit) = (ObjectType::Creature.bit(), ObjectType::Placeable.bit());
        let (high, low) = if placeable_bit > creature_bit { (p, c) } else { (c, p) };
        let both = creature_bit | placeable_bit;
        assert_eq!(get_team(&mut w, &[I(7), I(both)], 2), objects(&[high]));
        let low_bit = creature_bit.min(placeable_bit);
        assert_eq!(get_team(&mut w, &[I(7), I(low_bit | 1)], 2), objects(&[low]));
    }

    /// 0x0066E5F0-0x0066E608: the log of 0 or of a negative mask truncates to INT_MIN, a type nothing has: empty.
    #[test]
    fn get_team_0x0066e570_a_mask_of_zero_or_less_lists_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        join_team(&mut w, c, 7);
        for mask in [0, -1, i32::MIN] {
            assert_eq!(get_team(&mut w, &[I(7), I(mask)], 2), objects(&[]), "{mask}");
        }
    }

    /// 0x0066E618: team -1 is not looked up: the empty array, though an object never given a team holds -1.
    #[test]
    fn get_team_0x0066e570_team_minus_one_lists_nothing() {
        let (mut w, area) = world();
        let _never_joined = creature(&mut w, area, 0, Vec3::ZERO);
        let creature_bit = ObjectType::Creature.bit();
        assert_eq!(get_team(&mut w, &[I(-1), I(creature_bit)], 2), objects(&[]));
        assert_eq!(get_team(&mut w, &[I(-1)], 1), objects(&[]));
    }

    /// 0x0066E631: the area searched is the module's current one, the controlled creature's, not the caller's: moving
    /// the controlled creature moves the list with it.
    #[test]
    fn get_team_0x0066e570_lists_the_current_areas_team() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let here = creature(&mut w, area, 0, Vec3::ZERO);
        let there = creature(&mut w, other, 0, Vec3::ZERO);
        join_team(&mut w, here, 7);
        join_team(&mut w, there, 7);
        let controlled = crate::game::party::selection::controlled(w.party_state());
        assert_eq!(crate::game::party::selection::current_area(&w), Some(area));
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [here]);
        w.put_in_area(controlled, other);
        assert_eq!(crate::game::party::selection::current_area(&w), Some(other));
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [there]);
    }

    /// 0x0066E5AF, 0x0066E5EA: a team or a type that is not an int fails the command (-639) and pushes nothing.
    #[test]
    fn get_team_0x0066e570_fails_without_ints() {
        let (mut w, _) = world();
        assert!(get_team(&mut w, &[F(7.0)], 1).is_none());
        assert!(get_team(&mut w, &[I(7), F(32.0)], 2).is_none());
    }

    /// A host whose tables 5 and -1 both hold, at row ID 2 and column hash 70, the int 11, at row 3 and hash 70 the int
    /// -4, and no other cell. Each cell asked is written down: (table, hash, row).
    #[derive(Default)]
    struct Cells {
        asked: RefCell<Vec<(i32, i32, i32)>>,
    }

    impl Data for Cells {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
            self.asked.borrow_mut().push((table, column_hash, row));
            match (table, column_hash, row) {
                (5 | -1, 70, 2) => Some(11),
                (5 | -1, 70, 3) => Some(-4),
                _ => None,
            }
        }
    }

    /// GETHASHEDM2DAINT 0x00654700 pops the table (0x0065472D), the column hash (0x0065474C), then the row
    /// (0x00654760), and asks the table's getter (row, hash) (0x0065478E-0x0065479A): the cell's int is pushed as it
    /// is, a negative one too (0x0065479C-0x006547A7), one int, the value beneath kept.
    #[test]
    fn get_hashed_m2da_int_0x00654700_pushes_the_cell_at_the_row_and_hash() {
        let host = Cells::default();
        let got = over_host(Some(&host), GET_HASHED_M2DA_INT, &[I(5), I(70), I(2)]);
        assert_eq!(got, (true, vec![I(BENEATH), I(11)]));
        assert_eq!(*host.asked.borrow(), [(5, 70, 2)]);
        let negative = over_host(Some(&host), GET_HASHED_M2DA_INT, &[I(5), I(70), I(3)]);
        assert_eq!(negative, (true, vec![I(BENEATH), I(-4)]));
    }

    /// 0x0065476C-0x0065476F: table -1 asks no table, even one the host would answer for, and pushes 0, the answer's
    /// start (0x00654725).
    #[test]
    fn get_hashed_m2da_int_0x00654700_asks_no_table_for_minus_one() {
        let host = Cells::default();
        let got = over_host(
            Some(&host),
            GET_HASHED_M2DA_INT,
            &[I(HASHED_M2DA_NO_TABLE), I(70), I(2)],
        );
        assert_eq!(got, (true, vec![I(BENEATH), I(0)]));
        assert!(host.asked.borrow().is_empty());
    }

    /// 0 pushed: a table the install lacks (FindTable null, 0x00654782), or no tables at all; a row or a hash the table
    /// lacks leaves the answer at 0 (0x00654725, 0x0065479C), the hash and the row the other way round too.
    #[test]
    fn get_hashed_m2da_int_0x00654700_pushes_zero_for_a_missing_table_or_cell() {
        let host = Cells::default();
        for (host, cells) in [
            (Some(&host), [I(6), I(70), I(2)]),
            (None, [I(5), I(70), I(2)]),
            (Some(&host), [I(5), I(71), I(2)]),
            (Some(&host), [I(5), I(70), I(4)]),
            (Some(&host), [I(5), I(2), I(70)]),
        ] {
            let got = over_host(host.map(|h| h as &dyn Data), GET_HASHED_M2DA_INT, &cells);
            assert_eq!(got, (true, vec![I(BENEATH), I(0)]), "{cells:?}");
        }
    }

    /// 0x0065472D, 0x0065474C, 0x00654760: any pop that is not an int is the command's error (0x00654736): no table
    /// asked and no answer pushed.
    #[test]
    fn get_hashed_m2da_int_0x00654700_fails_on_a_non_int_argument() {
        for cells in [
            [text("5"), I(70), I(2)],
            [I(5), text("5"), I(2)],
            [I(5), I(70), text("5")],
        ] {
            let host = Cells::default();
            let (answer, stack) = over_host(Some(&host), GET_HASHED_M2DA_INT, &cells);
            assert!(!answer, "{cells:?}");
            assert!(host.asked.borrow().is_empty(), "{cells:?}");
            assert!(!stack.contains(&I(11)) && !stack.contains(&I(0)), "{stack:?}");
        }
    }
}
