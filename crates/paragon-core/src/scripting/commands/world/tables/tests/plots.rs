use super::text;

use crate::math::Vec3;
use crate::scripting::commands::names::{GET_PLOT_SUMMARY, SET_PLOT_GIVER};
use crate::scripting::commands::world::locations::tests::{BENEATH, over, run_over};
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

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
