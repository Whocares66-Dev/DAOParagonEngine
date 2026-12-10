//! The plot script's event: on whom it runs, and what its strings, ints and object say.

use super::*;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_STRING, GET_EVENT_TYPE,
    INT_TO_STRING, OBJECT_TO_STRING, PRINT_STRING,
};
use crate::world::plots::flags::plot_flag;
use crate::world::plots::flags::set_plot_flag;
use crate::world::plots::flags::{GET_PLOT, SET_PLOT};

const PROBE_GUID: &str = "0123456789ABCDEF0123456789ABCDEF";
/// The probe plot's entry type.
const PROBE_TYPE: i32 = 7;

/// `probe`: prints its event's type, creator, OBJECT_SELF, strings 0 and 1, ints 1 to 5 and object 0; returns nothing.
fn probe() -> Script {
    let ev = || action(GET_CURRENT_EVENT, 0);
    let (from_int, from_object) = (|| Some(action(INT_TO_STRING, 1)), || Some(action(OBJECT_TO_STRING, 1)));
    // One line printed: the value got, turned to a string where it is not one.
    let print = |get: Vec<Op>, to_string: Option<Op>| {
        std::iter::once(int(0))
            .chain(get)
            .chain(to_string)
            .chain([action(PRINT_STRING, 2)])
    };
    let mut ops: Vec<Op> = Vec::new();
    ops.extend(print(vec![ev(), action(GET_EVENT_TYPE, 1)], from_int()));
    ops.extend(print(vec![ev(), action(GET_EVENT_CREATOR, 1)], from_object()));
    ops.extend(print(vec![Op::SelfObject], from_object()));
    for i in 0..2 {
        ops.extend(print(vec![int(i), ev(), action(GET_EVENT_STRING, 2)], None));
    }
    for i in 1..=5 {
        ops.extend(print(vec![int(i), ev(), action(GET_EVENT_INTEGER, 2)], from_int()));
    }
    ops.extend(print(vec![int(0), ev(), action(GET_EVENT_OBJECT, 2)], from_object()));
    ops.push(Op::Retn);
    Script::assemble("probe", ops)
}

/// The probe plot (its file setting flag 3; flags 3, 127, 128 and 300) and `ret0` (a script returning 0, flag 256), the
/// scripts, and an owner creature: (world, scripts, owner).
fn probed() -> (World, Table, u32) {
    let probe_plot = PlotData {
        script: "probe".into(),
        entry_type: PROBE_TYPE,
        stored: [1 << 3, 0, 0, 0],
        ..quest_plot(PROBE_GUID, "probe", u32::MAX, [3, 127, 128, 300].map(bare_flag).into())
    };
    let ret0 = PlotData {
        script: "ret0".into(),
        ..quest_plot("ret0", "ret0", u32::MAX, vec![bare_flag(256)])
    };
    let mut w = plot_world([probe_plot, ret0]);
    let owner = w.add(ObjectType::Creature, "owner", "owner", OBJECT_INVALID, Vec3::ZERO);
    let scripts = [
        ("probe", probe()),
        ("ret0", Script::assemble("ret0", vec![int(0), Op::Retn])),
    ];
    let scripts = Table(scripts.into_iter().map(|(n, s)| (n.to_owned(), Arc::new(s))).collect());
    (w, scripts, owner)
}

/// A read or a set the plot script hears.
#[derive(Clone, Copy)]
enum Asked {
    Read {
        key: &'static str,
        flag: i32,
        asked: bool,
    },
    Set {
        key: &'static str,
        flag: i32,
        value: bool,
        asked: bool,
    },
}

/// What the probe printed for `asked`, run in `w` with `owner` as the owner.
fn printed_for(w: &mut World, scripts: &mut Table, owner: u32, asked: Asked) -> Vec<String> {
    let mut f = plot_game(w, Some(scripts));
    match asked {
        Asked::Read { key, flag, asked } => {
            plot_flag(&mut f.game, key, flag, owner, asked);
        }
        Asked::Set {
            key,
            flag,
            value,
            asked,
        } => set_plot_flag(&mut f.game, key, flag, value, owner, asked),
    }
    f.game.take_printed()
}

/// When a plot's script is run, the plot manager shall immediately run it on the controlled creature, the event's
/// creator, string 0 the GUID, string 1 the resref, int 5 the entry type, object 0 the owner.
/// [RunPlotScript 0x0075BEA0; GetPlotFlag 0x0075EA60, SetPlotFlag 0x0075F7E0]
#[test]
fn the_plot_script_runs_on_the_controlled_creature_with_the_plots_names() {
    struct Case {
        name: &'static str,
        asked: Asked,
        kind: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a read by resref", asked: Asked::Read { key: "probe", flag: 300, asked: false }, kind: GET_PLOT },
        Case { name: "a read by GUID", asked: Asked::Read { key: PROBE_GUID, flag: 300, asked: false }, kind: GET_PLOT },
        Case { name: "a set", asked: Asked::Set { key: "probe", flag: 300, value: true, asked: false }, kind: SET_PLOT },
    ];
    for case in cases {
        let (mut w, mut scripts, owner) = probed();
        let a = w.add(ObjectType::Creature, "a", "a", OBJECT_INVALID, Vec3::ZERO);
        w.party_state_mut().selection.put(&[a]);
        let log = printed_for(&mut w, &mut scripts, owner, case.asked);
        let (kind, a, owner) = (case.kind.to_string(), a.to_string(), owner.to_string());
        let want = [
            kind,
            a.clone(),
            a,
            PROBE_GUID.into(),
            "probe".into(),
            PROBE_TYPE.to_string(),
            owner,
        ];
        // type, creator, OBJECT_SELF, string 0, string 1, int 5, object 0.
        let got = [0, 1, 2, 3, 4, 9, 10].map(|i| log[i].clone());
        assert_eq!(got, want, "{}", case.name);
    }
}

/// When a plot's script is run, the plot manager shall immediately give it int 1 the flag, int 2 the new value, int 3
/// the old (0 for a read or a defined flag), int 4 = 1 for a flag of 128 and up.
/// [RunPlotScript 0x0075BEA0; GetPlotFlag 0x0075ECD0; SetPlotFlag 0x0075FA43, 0x0075F995]
#[test]
fn the_plot_script_hears_the_flag_its_new_value_its_old_and_whether_it_is_defined() {
    struct Case {
        name: &'static str,
        asked: Asked,
        ints: [&'static str; 4],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a stored set FALSE, its file's TRUE", asked: Asked::Set { key: "probe", flag: 3, value: false, asked: true }, ints: ["3", "0", "1", "0"] },
        Case { name: "a stored set TRUE, never set", asked: Asked::Set { key: "probe", flag: 127, value: true, asked: true }, ints: ["127", "1", "0", "0"] },
        Case { name: "a stored read of a TRUE flag", asked: Asked::Read { key: "probe", flag: 3, asked: true }, ints: ["3", "0", "0", "0"] },
        Case { name: "the last stored flag read", asked: Asked::Read { key: "probe", flag: 127, asked: true }, ints: ["127", "0", "0", "0"] },
        Case { name: "the first defined flag read", asked: Asked::Read { key: "probe", flag: 128, asked: false }, ints: ["128", "0", "0", "1"] },
        Case { name: "a defined set TRUE", asked: Asked::Set { key: "probe", flag: 300, value: true, asked: false }, ints: ["300", "1", "0", "1"] },
    ];
    for case in cases {
        let (mut w, mut scripts, owner) = probed();
        let log = printed_for(&mut w, &mut scripts, owner, case.asked);
        assert_eq!([&*log[5], &*log[6], &*log[7], &*log[8]], case.ints, "{}", case.name);
    }
}

/// If there is no controlled creature, then the plot manager shall never run a plot's script, and a defined flag shall
/// read TRUE. [RunPlotScript 0x0075BEA0: the party and controlled creature tests at its head]
#[test]
fn with_no_controlled_creature_no_plot_script_runs_and_a_defined_flag_reads_true() {
    let (mut w, mut scripts, owner) = probed();
    w.party_state_mut().selection.put(&[]);
    let mut f = plot_game(&mut w, Some(&mut scripts));
    assert!(
        plot_flag(&mut f.game, "ret0", 256, owner, false),
        "ret0 answers FALSE when it runs"
    );
    plot_flag(&mut f.game, "probe", 300, owner, false);
    set_plot_flag(&mut f.game, "probe", 3, false, owner, true);
    assert!(f.game.printed().is_empty(), "{:?}", f.game.printed());
}
