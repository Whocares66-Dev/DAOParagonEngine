//! The plot script's event: on whom it runs, and what its strings, ints and object say.

use super::*;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_STRING, GET_EVENT_TYPE,
    INT_TO_STRING, OBJECT_TO_STRING, PRINT_STRING,
};
use crate::world::plots::flags::plot_flag;
use crate::world::plots::flags::set_plot_flag;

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

/// RunPlotScript (0x0075BEA0) runs on the controlled creature. The probe prints the event type,
/// creator, OBJECT_SELF, GUID, resref, flag, new value, old value, defined bit, entry type and owner.
/// [GetPlotFlag 0x0075EA60, SetPlotFlag 0x0075F7E0]
#[test]
fn the_controlled_creature_hears_the_plot_event_and_its_arguments() {
    // Read when value is None. Only stored flags need an explicit request for a script.
    for (key, flag, value, kind, new, old, defined) in [
        ("probe", 300, None, "28", "0", "0", "1"),
        (PROBE_GUID, 300, None, "28", "0", "0", "1"),
        ("probe", 300, Some(true), "27", "1", "0", "1"),
        ("probe", 3, Some(false), "27", "0", "1", "0"),
        ("probe", 127, Some(true), "27", "1", "0", "0"),
        ("probe", 3, None, "28", "0", "0", "0"),
        ("probe", 127, None, "28", "0", "0", "0"),
        ("probe", 128, None, "28", "0", "0", "1"),
    ] {
        let (mut w, mut scripts, owner) = probed();
        let controlled = w.add(ObjectType::Creature, "a", "a", OBJECT_INVALID, Vec3::ZERO);
        w.party_state_mut().selection.put(&[controlled]);
        let mut f = plot_game(&mut w, Some(&mut scripts));
        let ask = flag < 128;
        if let Some(set) = value {
            set_plot_flag(&mut f.game, key, flag, set, owner, ask);
        } else {
            plot_flag(&mut f.game, key, flag, owner, ask);
        }
        let controlled = controlled.to_string();
        let flag_text = flag.to_string();
        let owner_text = owner.to_string();
        let expected = [
            kind,
            &controlled,
            &controlled,
            PROBE_GUID,
            "probe",
            &flag_text,
            new,
            old,
            defined,
            "7",
            &owner_text,
        ];
        assert_eq!(f.game.printed(), expected, "{key}, flag {flag}, value {value:?}");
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
