//! The modal list's requirements: the sustained modes a creature has on, switched by the scripts
//! (`ForScript_Engine_SetModalAbilityGUI` 0x0071DA90, the list's one writer), their blend trees, what the interface is
//! told and what the player's order reads of it, and the engine's requests to switch a mode off (`CheckModalAbilities`
//! 0x0071DEE0, `CCCreature::SwitchModalAbilityOff` 0x006B9970), which the creature's script answers.

use super::*;
use crate::animation::trees::{APPLY_FIRST, REMOVE};
use crate::game::combat::modal::{
    ANIM_MODAL_ENTER, ANIM_MODAL_EXIT, MODE_NO_INSTANCE, MODE_ON, TYPE_SHAPECHANGE, is_mode_on, order_sees_mode_on,
};
use crate::game::commands::{CommandData, PLAY_ANIMATION, USE_ABILITY, WAIT};
use crate::game::effects::EffectData;
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND};
use crate::scripting::commands::names::{
    CLEAR_ALL_COMMANDS, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT, SET_APPEARANCE_TYPE,
    SET_CREATURE_GENDER, SET_LOCAL_INT, SET_LOCAL_OBJECT,
};

/// shapechange.gda's Black Bear and Spider, both in Condition_Group 17007 as every form's ability is (abi_base); the
/// bear's BlendTree `bear_tree`.
const BEAR: i32 = 17010;
const SPIDER: i32 = 17008;
const FORMS: i32 = 17007;
/// A mode of no group whose AutoCancel has bit 0, and one of no group without it; neither has a BlendTree.
const PLAIN: i32 = 100;
const OTHER: i32 = 300;
/// The appearance row the creatures are made with, and another.
const MADE_AS: i32 = 3;
const ANOTHER_ROW: i32 = 9;
/// abi_base's AbilityType of a talent.
const TALENT: i32 = 1;
/// bitm_base's ModalabilityBlendTree column, read by its hash (0x074DC804, `Engine_SetModalAbilityGUI` 0x0071DA90): 0
/// for a base item that bars a mode's tree, 1 for one that lets it play.
const ALLOWS_TREE: i32 = 0x074D_C804;
const BARS_TREE: i32 = 3;
const LETS_TREE: i32 = 4;
/// A base item bitm_base has no row for.
const NO_BASE_ROW: i32 = 99;
/// The creature's script, as ability_core answers a COMMAND_PENDING.
const MODE_CORE: &str = "mode_core";

/// The tables with the four modes: their type, group, AutoCancel and the bear's tree, and the two bases' column.
fn mode_rows() -> TableRows {
    let mut rows = rows()
        .text(abi_base::ID, "BlendTree", BEAR, "bear_tree")
        .int_hashed(bitm_base::ID, ALLOWS_TREE, BARS_TREE, 0)
        .int_hashed(bitm_base::ID, ALLOWS_TREE, LETS_TREE, 1);
    for (ability, group, auto_cancel) in [(BEAR, FORMS, 0), (SPIDER, FORMS, 0), (PLAIN, 0, 1), (OTHER, 0, 0)] {
        rows = rows
            .int(abi_base::ID, "AbilityType", ability, TALENT)
            .int(abi_base::ID, "Condition_Group", ability, group)
            .int(abi_base::ID, "AutoCancel", ability, auto_cancel);
    }
    rows
}

/// abi_base for the walk's own modes: each `(column, row, value)` given, every listed mode's BlendTree `t<mode>` (so
/// each mode asked off under a command shows as its tree taken off), a cell not given a miss.
fn walk_rows(cells: &[(&str, i32, i32)], modes: &[i32]) -> TableRows {
    let mut rows = TableRows::default();
    for &(column, row, value) in cells {
        rows = rows.int(abi_base::ID, column, row, value);
    }
    for &mode in modes {
        rows = rows.text(abi_base::ID, "BlendTree", mode, &format!("t{mode}"));
    }
    rows
}

/// The script of a creature that answers a switch-off's COMMAND_PENDING by switching the event's int 1 off
/// (Engine_SetModalAbilityGUI(OBJECT_SELF, GetEventInteger(ev, 1), FALSE)), keeping the event's ints 0 and 1, objects
/// 0 and 1 and creator as the locals i0, i1, o0, o1, creator.
fn switches_off() -> Arc<Script> {
    let event = || Op::Action {
        command: GET_CURRENT_EVENT,
        args: 0,
    };
    let keep = |read: u16, store: u16, index: i32, local: String| {
        [
            Op::Const(I(index)),
            event(),
            Op::Action { command: read, args: 2 },
            Op::Const(Value::String(local.into())),
            Op::SelfObject,
            Op::Action {
                command: store,
                args: 3,
            },
        ]
    };
    let mut ops = Vec::new();
    for i in 0..2 {
        ops.extend(keep(GET_EVENT_INTEGER, SET_LOCAL_INT, i, format!("i{i}")));
        ops.extend(keep(GET_EVENT_OBJECT, SET_LOCAL_OBJECT, i, format!("o{i}")));
    }
    ops.extend([
        event(),
        Op::Action {
            command: GET_EVENT_CREATOR,
            args: 1,
        },
        Op::Const(Value::String("creator".into())),
        Op::SelfObject,
        Op::Action {
            command: SET_LOCAL_OBJECT,
            args: 3,
        },
        Op::Const(I(0)),
        Op::Const(I(1)),
        event(),
        Op::Action {
            command: GET_EVENT_INTEGER,
            args: 2,
        },
        Op::SelfObject,
        Op::Action {
            command: ENGINE_SET_MODAL_ABILITY_GUI,
            args: 3,
        },
    ]);
    script(MODE_CORE, ops)
}

/// The script of a creature that answers nothing: every mode asked off stays on.
fn answers_nothing() -> Arc<Script> {
    script(MODE_CORE, Vec::new())
}

/// The script of a creature that answers by clearing its commands (ClearAllCommands(OBJECT_SELF, 1)).
fn clears_its_commands() -> Arc<Script> {
    script(
        MODE_CORE,
        vec![
            Op::Const(I(1)),
            Op::SelfObject,
            Op::Action {
                command: CLEAR_ALL_COMMANDS,
                args: 2,
            },
            Op::MovSp(-4),
        ],
    )
}

/// A creature made as [`MADE_AS`] with `modes_on` on, its script `answer`.
fn moded(modes_on: &[i32], answer: Arc<Script>) -> (World, Scripts, u32) {
    let (mut w, c) = scene();
    with_script(&mut w, c, MODE_CORE);
    of_appearance(&mut w, c, MADE_AS);
    in_modes(&mut w, c, modes_on);
    (w, Scripts::default().with(answer), c)
}

/// A shapechange effect of `ability`, permanent and valid, as the shape's apply leaves it.
fn shape(ability: i32) -> EffectData {
    EffectData {
        kind: TYPE_SHAPECHANGE,
        ability,
        duration_type: crate::game::effects::DURATION_PERMANENT,
        ..EffectData::default()
    }
}

/// A use-ability command of `ability` on `c` itself, as the player's order makes it.
fn use_on_self(ability: i32, c: u32) -> CommandData {
    CommandData {
        kind: USE_ABILITY,
        ints: vec![ability],
        floats: vec![-1.0],
        objects: vec![c],
        ..CommandData::default()
    }
}

/// What a `CheckModalAbilities` call asks: the AutoCancel modes, the modes of `ability`'s group, every mode but the
/// shape's.
#[derive(Clone, Copy, Debug)]
struct Ask {
    auto_cancel: bool,
    ability: i32,
    shapechange: bool,
}

/// `Ask` of its three arguments, in `CheckModalAbilities`' order.
fn ask(auto_cancel: bool, ability: i32, shapechange: bool) -> Ask {
    Ask {
        auto_cancel,
        ability,
        shapechange,
    }
}

/// `ability` switched on or off for `c` by the scripts (not a save's quiet switch), with `rows`.
fn switch(w: &mut World, rows: &TableRows, c: u32, ability: i32, on: bool) {
    rule_with(w, rows, |f| {
        crate::game::combat::modal::set_modal_ability(&mut f.game, c, ability, on, false);
    });
}

/// The engine's check of `c`'s modes, as `ask` says.
fn check(w: &mut World, rows: &TableRows, scripts: &mut Scripts, c: u32, ask: Ask) {
    rule_in(w, rows, Some(scripts), |f| {
        crate::game::combat::modal::check_modal_abilities(
            &mut f.game,
            c,
            ask.auto_cancel,
            ask.ability,
            ask.shapechange,
        );
    });
}

/// The modes [`check`] asked off on `c`, in order, as the trees the switch-offs took off under the command under way.
fn asked_off(w: &mut World, rows: &TableRows, scripts: &mut Scripts, c: u32, ask: Ask) -> Vec<i32> {
    check(w, rows, scripts, c, ask);
    trees_off_at_once(w, c)
        .into_iter()
        .map(|t| t[1..].parse().unwrap())
        .collect()
}

/// When a script switches a mode on or off, the modal list shall immediately list it last on and take only it out off,
/// the others kept in order, IsModalAbilityActive answering the same. [ForScript_Engine_SetModalAbilityGUI 0x0071DA90:
/// VectorRemoveValue 0x004E9640 at 0x0071DBB6..0x0071DBCA, the append at 0x0071DC2C; IsModalAbilityActive 0x0066DD80]
#[test]
fn a_mode_switched_on_is_listed_last_and_one_switched_off_alone_leaves() {
    struct Row {
        case: &'static str,
        before: &'static [i32],
        /// The ability and the switch the script passes, the ability popped first.
        switch: (i32, i32),
        after: &'static [i32],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "on: last", before: &[SPIDER], switch: (BEAR, 1), after: &[SPIDER, BEAR] },
        Row { case: "on by 2: any switch but 0 is on", before: &[], switch: (BEAR, 2), after: &[BEAR] },
        Row { case: "on by -1", before: &[SPIDER], switch: (OTHER, -1), after: &[SPIDER, OTHER] },
        Row { case: "on again: no change, not moved", before: &[BEAR, SPIDER], switch: (BEAR, 1), after: &[BEAR, SPIDER] },
        Row { case: "off: only it, the order kept", before: &[SPIDER, OTHER, PLAIN], switch: (OTHER, 0), after: &[SPIDER, PLAIN] },
        Row { case: "off of one not listed: no change", before: &[SPIDER, PLAIN], switch: (BEAR, 0), after: &[SPIDER, PLAIN] },
        Row { case: "on after an off: the end of the order, not its id's place", before: &[BEAR, PLAIN], switch: (OTHER, 1), after: &[BEAR, PLAIN, OTHER] },
    ];
    for row in rows {
        let (mut w, c) = scene();
        in_modes(&mut w, c, row.before);
        let (ability, switch) = row.switch;
        assert!(
            run(&mut w, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(ability), I(switch)]).is_empty(),
            "{}: pushes nothing",
            row.case
        );
        assert_eq!(modes(&w, c), row.after, "{}", row.case);
        for ability in [BEAR, SPIDER, PLAIN, OTHER] {
            assert_eq!(
                mode_on(&mut w, c, ability),
                row.after.contains(&ability),
                "{}: {ability}",
                row.case
            );
        }
        assert!(told(&mut w).is_empty(), "{}: no script event", row.case);
    }
    let (mut w, c) = scene();
    let no_object = c + 1000;
    rule(&mut w, |f| {
        crate::game::combat::modal::set_modal_ability(&mut f.game, no_object, BEAR, true, false);
    });
    assert!(
        modes(&w, c).is_empty() && queued(&w, c).is_empty(),
        "no creature: nothing listed or queued"
    );
    assert!(
        run(&mut w, ENGINE_SET_MODAL_ABILITY_GUI, &[O(no_object), I(BEAR), I(1)]).is_empty(),
        "no object: the script's switch pushes nothing"
    );
    assert!(
        !mode_on(&mut w, no_object, BEAR),
        "no object: IsModalAbilityActive answers 0"
    );
    let area = area_of(&w, c);
    let p = placeable(&mut w, area);
    assert!(run(&mut w, ENGINE_SET_MODAL_ABILITY_GUI, &[O(p), I(BEAR), I(1)]).is_empty());
    assert!(
        modes(&w, p).is_empty() && interface_told(&w, p).is_empty(),
        "a placeable: nothing listed or told"
    );
    in_modes(&mut w, p, &[BEAR]);
    assert!(
        !mode_on(&mut w, p, BEAR),
        "a placeable answers 0 whatever its list holds"
    );
}

/// When a switch changes the list for an ability with a BlendTree, the modal list shall immediately queue at the front
/// one static play-animation command of the tree: row 0x88 on, 0x89 off. [ForScript_Engine_SetModalAbilityGUI
/// 0x0071DA90: 0x0071DC6C..0x0071DC89 on, 0x0071DBFB..0x0071DC16 off; QueuePlayAnimation 0x0073D150 with front 1]
#[test]
fn a_change_queues_the_modes_tree_at_the_front_of_the_queue() {
    struct Row {
        case: &'static str,
        before: &'static [i32],
        on: bool,
        quiet: bool,
        row: i32,
        kind: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a script's on: 0x88, the tree applied first", before: &[], on: true, quiet: false, row: ANIM_MODAL_ENTER, kind: APPLY_FIRST },
        Row { case: "a save load's quiet on: 0x88, the tree last in the list", before: &[], on: true, quiet: true, row: ANIM_MODAL_ENTER, kind: 0 },
        Row { case: "a script's off: 0x89, removed", before: &[BEAR], on: false, quiet: false, row: ANIM_MODAL_EXIT, kind: REMOVE },
        Row { case: "a quiet off: 0x89, removed all the same", before: &[BEAR], on: false, quiet: true, row: ANIM_MODAL_EXIT, kind: REMOVE },
    ];
    let mode_rows = mode_rows();
    for row in rows {
        let (mut w, c) = scene();
        in_modes(&mut w, c, row.before);
        queue_wait(&mut w, c);
        rule_with(&mut w, &mode_rows, |f| {
            crate::game::combat::modal::set_modal_ability(&mut f.game, c, BEAR, row.on, row.quiet);
        });
        let expected = TreeCommand {
            row: row.row,
            kind: row.kind,
            tree: "bear_tree".into(),
            is_static: true,
        };
        assert_eq!(tree_commands(&w, c), [expected], "{}", row.case);
        assert_eq!(
            queued(&w, c),
            [PLAY_ANIMATION, WAIT],
            "{}: in front of the wait",
            row.case
        );
    }
    let (mut w, c) = scene();
    run_with(
        &mut w,
        &mode_rows,
        c,
        ENGINE_SET_MODAL_ABILITY_GUI,
        &[O(c), I(BEAR), I(1)],
    );
    assert_eq!(
        tree_commands(&w, c)[0].kind,
        APPLY_FIRST,
        "the script command passes quiet 0 (0x00669EF9)"
    );
}

/// When a mode's blend tree is queued on enter or exit (whether by Engine_SetModalAbilityGUI or idle
/// SwitchModalAbilityOff), the play-animation command shall immediately carry BLOCK_BLEND_FOLLOW_ON (1) in data int 7
/// and play its opening clip at Blend::TRANSITION (3.0). [CCCreatureStats::Engine_SetModalAbilityGUI 0x0071DA90,
/// CCCreatureStats.cpp:1731,1748; CCCreature::SwitchModalAbilityOff 0x006B9970, CCCreature.cpp:10481;
/// CCObject::QueuePlayAnimation 0x0073D150, CCObjectCommandQueue.cpp:411; CSSubActionHandler::PlayAnimation
/// 0x007A4390, 0x007A456B]
#[test]
fn modal_blend_tree_commands_set_follow_on_blend_and_play_at_transition_rate() {
    use crate::game::commands::animation::{
        AnimationStep, BLOCK_BLEND_FOLLOW_ON, BLOCK_BLEND_INT, Blend, PlayRows, PlayingAnimation,
    };

    let anim_rows = TableRows::default()
        .text(crate::tables::anim_base::ID, "AnimName", ANIM_MODAL_ENTER, "modalenter")
        .text(crate::tables::anim_base::ID, "AnimName", ANIM_MODAL_EXIT, "modalexit");
    let play_rows = PlayRows {
        length: &|_| 1.0,
        step_length: &|_| 1.0,
        loops: &|_| false,
        deactivating: false,
    };
    let assert_transition = |w: &World, c: u32, expected_row: i32, case: &str| {
        let cmd = w
            .orders(c)
            .unwrap()
            .commands
            .iter()
            .find(|cmd| cmd.kind == PLAY_ANIMATION)
            .expect(case);
        assert_eq!(cmd.int(0), expected_row, "{case}: row");
        assert_eq!(
            cmd.int(BLOCK_BLEND_INT),
            BLOCK_BLEND_FOLLOW_ON,
            "{case}: int 7 == BLOCK_BLEND_FOLLOW_ON"
        );
        let step = PlayingAnimation::new(cmd).step(&anim_rows, &play_rows);
        match step {
            AnimationStep::Run {
                first: Some(first),
                blend,
                ..
            } => {
                assert_eq!(first.row, expected_row, "{case}: first clip row");
                assert_eq!(first.blend, Blend::TRANSITION, "{case}: first clip blend 3.0");
                assert_eq!(blend, Blend::TRANSITION, "{case}: step blend 3.0");
            }
            other => panic!("{case}: expected AnimationStep::Run with first clip, got {other:?}"),
        }
    };

    let mode_rows = mode_rows();
    for (case, before, on, quiet, expected_row) in [
        (
            "Engine_SetModalAbilityGUI enter",
            &[][..],
            true,
            false,
            ANIM_MODAL_ENTER,
        ),
        (
            "Engine_SetModalAbilityGUI quiet enter",
            &[],
            true,
            true,
            ANIM_MODAL_ENTER,
        ),
        ("Engine_SetModalAbilityGUI exit", &[BEAR], false, false, ANIM_MODAL_EXIT),
    ] {
        let (mut w, c) = scene();
        in_modes(&mut w, c, before);
        rule_with(&mut w, &mode_rows, |f| {
            crate::game::combat::modal::set_modal_ability(&mut f.game, c, BEAR, on, quiet);
        });
        assert_transition(&w, c, expected_row, case);
    }

    let (mut w, mut scripts, c) = moded(&[BEAR], answers_nothing());
    assert!(order_mode_off(&mut w, &mode_rows, &mut scripts, c, BEAR));
    assert_transition(&w, c, ANIM_MODAL_EXIT, "SwitchModalAbilityOff idle exit");
}

/// If a switch changes nothing, or the ability has no BlendTree, or each hand holds a base that bars it, then the modal
/// list shall never queue a tree command for it. [ForScript_Engine_SetModalAbilityGUI 0x0071DA90: the jumps at
/// 0x0071DBBD and 0x0071DC2C; the BlendTree 0x70F463FA; bitm_base 0x074DC804, an empty hand and a missing row reading
/// 1]
#[test]
fn only_a_real_change_a_tree_and_a_hand_that_allows_it_queue_the_tree() {
    struct Row {
        case: &'static str,
        main: Option<i32>,
        off: Option<i32>,
        ability: i32,
        switches: &'static [bool],
        trees: usize,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "on twice: one tree", main: None, off: None, ability: BEAR, switches: &[true, true], trees: 1 },
        Row { case: "on, off, off: two", main: None, off: None, ability: BEAR, switches: &[true, false, false], trees: 2 },
        Row { case: "two barring hands: none on or off", main: Some(BARS_TREE), off: Some(BARS_TREE), ability: BEAR, switches: &[true, false], trees: 0 },
        Row { case: "a barring hand and an empty one: the empty allows", main: Some(BARS_TREE), off: None, ability: BEAR, switches: &[true, false], trees: 2 },
        Row { case: "a barring hand and a base with no row: the missing row allows", main: Some(BARS_TREE), off: Some(NO_BASE_ROW), ability: BEAR, switches: &[true], trees: 1 },
        Row { case: "a barring hand and an allowing one", main: Some(BARS_TREE), off: Some(LETS_TREE), ability: BEAR, switches: &[true], trees: 1 },
        Row { case: "no tree: none", main: None, off: None, ability: OTHER, switches: &[true, false], trees: 0 },
    ];
    let mode_rows = mode_rows();
    for row in rows {
        let (mut w, c) = scene();
        for (slot, base) in [(SLOT_MAIN, row.main), (SLOT_OFFHAND, row.off)] {
            if let Some(base) = base {
                in_hand(&mut w, c, slot, base);
            }
        }
        for &on in row.switches {
            switch(&mut w, &mode_rows, c, row.ability, on);
        }
        assert_eq!(tree_commands(&w, c).len(), row.trees, "{}", row.case);
        let listed = row.switches.last() == Some(&true);
        assert_eq!(
            modes(&w, c).contains(&row.ability),
            listed,
            "{}: the list changes all the same",
            row.case
        );
    }
}

/// When a script switches a mode for a creature with party data and the ability's instance, the modal list shall
/// immediately tell the interface 1 on, 0 off, and INT_MIN for a switch that changed nothing.
/// [ForScript_Engine_SetModalAbilityGUI 0x0071DA90: EBP 0x80000000 past 0x0071DBBD and 0x0071DC2C;
/// SetAbilityGuiAttribute 0x00719A40]
#[test]
fn the_interface_is_told_each_switch_and_int_min_for_a_repeat() {
    struct Row {
        case: &'static str,
        before: &'static [i32],
        on: bool,
        told: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "on", before: &[], on: true, told: MODE_ON },
        Row { case: "off", before: &[OTHER], on: false, told: 0 },
        Row { case: "on again", before: &[OTHER], on: true, told: i32::MIN },
        Row { case: "off again", before: &[], on: false, told: i32::MIN },
    ];
    let mode_rows = mode_rows();
    for row in rows {
        let (mut w, c) = scene();
        party_data(&mut w, c);
        listed(&mut w, c, AbilityType::Talent, OTHER);
        in_modes(&mut w, c, row.before);
        switch(&mut w, &mode_rows, c, OTHER, row.on);
        assert_eq!(interface_told(&w, c), [(OTHER, row.told)], "{}", row.case);
    }
}

/// If the creature has no party data or the ability no instance (not held, no AbilityType, an item's with no item
/// instance), then the modal list shall never tell the interface; the list still switches. [SetAbilityGuiAttribute
/// 0x00719A40: the JZ at 0x00719A48 (+0x1B4 null), the JZ at 0x00719A58 (FindInstance 0x0062AF90 none); GetInstanceList
/// 0x00629F90]
#[test]
fn a_creature_without_the_instance_tells_the_interface_nothing() {
    struct Row {
        case: &'static str,
        party: bool,
        held: Option<i32>,
        ability: i32,
        item_instance: bool,
        told: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "no party data", party: false, held: Some(OTHER), ability: OTHER, item_instance: false, told: false },
        Row { case: "a talent not held", party: true, held: None, ability: OTHER, item_instance: false, told: false },
        Row { case: "no AbilityType", party: true, held: Some(NO_ROW), ability: NO_ROW, item_instance: false, told: false },
        Row { case: "an item's ability held, no item instance", party: true, held: Some(POTION), ability: POTION, item_instance: false, told: false },
        Row { case: "an item's ability among the item instances", party: true, held: None, ability: POTION, item_instance: true, told: true },
        Row { case: "a talent held, with party data", party: true, held: Some(OTHER), ability: OTHER, item_instance: false, told: true },
    ];
    let mode_rows = mode_rows();
    for row in rows {
        let (mut w, c) = scene();
        if row.party {
            party_data(&mut w, c);
        }
        if let Some(ability) = row.held {
            listed(&mut w, c, AbilityType::Talent, ability);
        }
        if row.item_instance {
            let ring = item(&mut w, "ring", MELEE);
            item_instance(&mut w, c, row.ability, "ring", ring);
        }
        switch(&mut w, &mode_rows, c, row.ability, true);
        let expected: &[(i32, i32)] = if row.told { &[(row.ability, MODE_ON)] } else { &[] };
        assert_eq!(interface_told(&w, c), expected, "{}", row.case);
        assert_eq!(modes(&w, c), [row.ability], "{}: listed", row.case);
    }
}

/// When the player's order reads a mode's status, the modal list shall immediately answer the value last told the
/// ability's instance (never told: 1 listed, else 0), -1 with no party data or instance. [IsModeOn 0x0071A1A0: the JZ
/// at 0x0071A1A8, the JZ at 0x0071A1B8, Attribute::Get of +0x68 at 0x0071A1BD; FindInstance 0x0062AF90]
#[test]
fn the_order_reads_the_status_last_told_not_the_list() {
    struct Row {
        case: &'static str,
        party: bool,
        held: bool,
        switches: &'static [bool],
        stored: Option<i32>,
        status: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "never switched: 0", party: true, held: true, switches: &[], stored: None, status: 0 },
        Row { case: "on: 1", party: true, held: true, switches: &[true], stored: None, status: MODE_ON },
        Row { case: "off: 0", party: true, held: true, switches: &[true, false], stored: None, status: 0 },
        Row { case: "a repeat: INT_MIN, though listed", party: true, held: true, switches: &[true, true], stored: None, status: i32::MIN },
        Row { case: "the pending step's 0 over an on: 0, though listed", party: true, held: true, switches: &[true], stored: Some(0), status: 0 },
        Row { case: "any value stored: as stored", party: true, held: true, switches: &[true], stored: Some(5), status: 5 },
        Row { case: "no party data: -1, though listed", party: false, held: true, switches: &[true], stored: None, status: MODE_NO_INSTANCE },
        Row { case: "not held: -1, though listed", party: true, held: false, switches: &[true], stored: None, status: MODE_NO_INSTANCE },
    ];
    let mode_rows = mode_rows();
    for row in rows {
        let (mut w, c) = scene();
        if row.party {
            party_data(&mut w, c);
        }
        if row.held {
            listed(&mut w, c, AbilityType::Talent, OTHER);
        }
        for &on in row.switches {
            switch(&mut w, &mode_rows, c, OTHER, on);
        }
        if let Some(value) = row.stored {
            stored_status(&mut w, c, OTHER, value);
        }
        assert_eq!(is_mode_on(&w, &mode_rows, c, OTHER), row.status, "{}", row.case);
        assert_eq!(
            order_sees_mode_on(&w, &mode_rows, c, OTHER),
            row.status == MODE_ON,
            "{}",
            row.case
        );
    }
    let (mut w, c) = scene();
    party_data(&mut w, c);
    listed(&mut w, c, AbilityType::Talent, OTHER);
    listed(&mut w, c, AbilityType::Talent, PLAIN);
    switch(&mut w, &mode_rows, c, PLAIN, true);
    assert_eq!(
        is_mode_on(&w, &mode_rows, c, OTHER),
        0,
        "another mode's switch leaves this one's"
    );
    in_modes(&mut w, c, &[OTHER, PLAIN]);
    assert_eq!(
        is_mode_on(&w, &mode_rows, c, OTHER),
        0,
        "listed by a save's load, not yet told"
    );
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = &mode_rows;
    crate::world::creature::model_loaded::on_model_loaded(
        &mut f.game,
        c,
        crate::world::creature::model_loaded::MODEL_LOADED,
    );
    assert_eq!(
        is_mode_on(&w, &mode_rows, c, OTHER),
        MODE_ON,
        "the model load's 1 (0x006C0560)"
    );
    let ring = item(&mut w, "ring", MELEE);
    item_instance(&mut w, c, POTION, "ring", ring);
    switch(&mut w, &mode_rows, c, POTION, true);
    assert_eq!(
        is_mode_on(&w, &mode_rows, c, POTION),
        MODE_ON,
        "an item's ability: its item instance"
    );
}

/// When the player orders an ability whose target type is not self alone, the player's order shall immediately use it
/// on the caster exactly when the mode's status is 1, not -1 or 0. [GameModeExplore's PerformAbility 0x00711B50: CMP of
/// ESP+0x1C with 1 at 0x00711CD3; IsModeOn 0x0071A1A0]
#[test]
fn the_order_uses_a_mode_on_the_caster_only_at_status_1() {
    use crate::gui::explore_targeting::on_caster;
    /// abi_base's TargetType bit of an enemy target.
    const ENEMY: i32 = 0x04;
    let mode_rows = mode_rows();
    let (mut w, c) = scene();
    in_modes(&mut w, c, &[OTHER]);
    assert!(
        !on_caster(ENEMY, false, order_sees_mode_on(&w, &mode_rows, c, OTHER)),
        "-1"
    );
    party_data(&mut w, c);
    listed(&mut w, c, AbilityType::Talent, OTHER);
    for (value, used_on_caster) in [(0, false), (MODE_ON, true)] {
        stored_status(&mut w, c, OTHER, value);
        assert_eq!(
            on_caster(ENEMY, false, order_sees_mode_on(&w, &mode_rows, c, OTHER)),
            used_on_caster,
            "{value}"
        );
    }
}

/// When the engine asks a listed mode off, the modal list shall immediately run COMMAND_PENDING on the creature's
/// script: int 0 25 (use ability), int 1 the mode, objects 0 and 1 and the creator the creature.
/// [CCCreature::SwitchModalAbilityOff 0x006B9970: the event run at 0x006B9A3C]
#[test]
fn a_switch_off_runs_command_pending_on_the_creatures_script() {
    let (mut w, mut scripts, c) = moded(&[BEAR], switches_off());
    assert!(order_mode_off(&mut w, &mode_rows(), &mut scripts, c, BEAR));
    assert_eq!(local_int(&w, c, "i0"), Some(USE_ABILITY));
    assert_eq!(local_int(&w, c, "i1"), Some(BEAR));
    for local in ["o0", "o1", "creator"] {
        assert_eq!(local_object(&w, c, local), Some(c), "{local}");
    }
}

/// After the engine asks a mode off, the modal list shall keep the mode listed until the creature's script unlists it.
/// [CCCreature::SwitchModalAbilityOff 0x006B9970: no write of the stats' +0xF8; ForScript_Engine_SetModalAbilityGUI
/// 0x0071DA90 the list's one writer]
#[test]
fn a_mode_asked_off_stays_until_the_script_unlists_it() {
    struct Row {
        case: &'static str,
        answer: fn() -> Arc<Script>,
        after: &'static [i32],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a script that switches it off", answer: switches_off, after: &[OTHER] },
        Row { case: "a script that answers nothing", answer: answers_nothing, after: &[BEAR, OTHER] },
    ];
    for row in rows {
        let (mut w, mut scripts, c) = moded(&[BEAR, OTHER], (row.answer)());
        assert!(
            order_mode_off(&mut w, &mode_rows(), &mut scripts, c, BEAR),
            "{}",
            row.case
        );
        assert_eq!(modes(&w, c), row.after, "{}", row.case);
    }
}

/// When the player orders a mode, the modal list shall immediately ask it off and queue no command where it is listed,
/// and leave the order to queue its use where it is not. [Orders::UseAbility 0x007F6690;
/// CCCreature::SwitchModalAbilityOff 0x006B9970]
#[test]
fn the_players_order_of_a_listed_mode_asks_it_off_and_queues_nothing() {
    let (mut w, mut scripts, c) = moded(&[OTHER], switches_off());
    assert!(
        order_mode_off(&mut w, &mode_rows(), &mut scripts, c, OTHER),
        "listed: asked off"
    );
    assert!(queued(&w, c).is_empty(), "no command queued");
    assert!(
        !order_mode_off(&mut w, &mode_rows(), &mut scripts, c, OTHER),
        "no longer listed: not a switch-off"
    );
}

/// After a switch-off's event, the modal list shall immediately take the mode's tree off: at once under a command under
/// way, else queued at the front as a static 0x89 removal; none without a tree. [CCCreature::SwitchModalAbilityOff
/// 0x006B9970: the empty BlendTree's jump 0x006B9A6D, GetCurrentCommandType 0x0073C600 at 0x006B9A75 after the event,
/// QueuePlayAnimation 0x006B9A83..0x006B9AC4, ApplyAnimationTree(2) 0x006B9AF0]
#[test]
fn a_switch_off_takes_the_tree_off_at_once_under_a_command_else_queues_it() {
    /// What the creature is doing when the mode is asked off.
    #[derive(Clone, Copy, Debug)]
    enum Doing {
        Nothing,
        WaitUnderWay,
        WaitQueued,
    }
    struct Row {
        case: &'static str,
        mode: i32,
        doing: Doing,
        answer: fn() -> Arc<Script>,
        at_once: &'static [&'static str],
        queue: &'static [i32],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "no command: the removal queued", mode: BEAR, doing: Doing::Nothing, answer: answers_nothing, at_once: &[], queue: &[PLAY_ANIMATION] },
        Row { case: "a command under way: applied at once, nothing queued", mode: BEAR, doing: Doing::WaitUnderWay, answer: answers_nothing, at_once: &["bear_tree"], queue: &[] },
        Row { case: "a command queued, not begun: queued in front of it", mode: BEAR, doing: Doing::WaitQueued, answer: answers_nothing, at_once: &[], queue: &[PLAY_ANIMATION, WAIT] },
        Row { case: "the script's own removal begins nothing: the engine's queued too", mode: BEAR, doing: Doing::Nothing, answer: switches_off, at_once: &[], queue: &[PLAY_ANIMATION, PLAY_ANIMATION] },
        Row { case: "a script that clears the commands: the engine's alone", mode: BEAR, doing: Doing::WaitQueued, answer: clears_its_commands, at_once: &[], queue: &[PLAY_ANIMATION] },
        Row { case: "no tree, no command: nothing", mode: OTHER, doing: Doing::Nothing, answer: answers_nothing, at_once: &[], queue: &[] },
        Row { case: "no tree, a command queued: nothing", mode: OTHER, doing: Doing::WaitQueued, answer: answers_nothing, at_once: &[], queue: &[WAIT] },
    ];
    let removal = TreeCommand {
        row: ANIM_MODAL_EXIT,
        kind: REMOVE,
        tree: "bear_tree".into(),
        is_static: true,
    };
    for row in rows {
        let (mut w, mut scripts, c) = moded(&[row.mode], (row.answer)());
        match row.doing {
            Doing::Nothing => {}
            Doing::WaitUnderWay => doing_wait(&mut w, c),
            Doing::WaitQueued => queue_wait(&mut w, c),
        }
        order_mode_off(&mut w, &mode_rows(), &mut scripts, c, row.mode);
        assert_eq!(trees_off_at_once(&mut w, c), row.at_once, "{}", row.case);
        assert_eq!(queued(&w, c), row.queue, "{}", row.case);
        assert!(
            tree_commands(&w, c).iter().all(|t| *t == removal),
            "{}: each a static 0x89 removal",
            row.case
        );
    }
}

/// When the engine checks a creature's modes, the modal list shall immediately ask off, once each, the listed modes
/// with AutoCancel bit 0 (if asked), of the ability's non-zero group, or not the shape's (if asked).
/// [CheckModalAbilities 0x0071DEE0: 0x0071E026..0x0071E049, 0x0071DF15, 0x0071E054..0x0071E07B, 0x0071E086..0x0071E097,
/// the jumps to the call at 0x0071E052 and 0x0071E084]
#[test]
fn the_check_asks_off_the_modes_its_three_tests_name() {
    struct Row {
        case: &'static str,
        cells: &'static [(&'static str, i32, i32)],
        listed: &'static [i32],
        shape: Option<i32>,
        ask: Ask,
        off: &'static [i32],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "AutoCancel & 1, asked", cells: &[("AutoCancel", 1, 1), ("AutoCancel", 2, 2), ("AutoCancel", 3, 3)], listed: &[1, 2, 3], shape: None, ask: ask(true, 0, false), off: &[1, 3] },
        Row { case: "AutoCancel not asked: none", cells: &[("AutoCancel", 1, 1), ("AutoCancel", 3, 3)], listed: &[1, 2, 3], shape: None, ask: ask(false, 0, false), off: &[] },
        Row { case: "the ability's group, itself included", cells: &[("Condition_Group", 10, 7), ("Condition_Group", 11, 8), ("Condition_Group", 12, 7), ("Condition_Group", 13, 0)], listed: &[10, 11, 12, 13], shape: None, ask: ask(false, 10, false), off: &[10, 12] },
        Row { case: "the group of an ability not listed", cells: &[("Condition_Group", 10, 7), ("Condition_Group", 11, 8), ("Condition_Group", 12, 7), ("Condition_Group", 14, 7)], listed: &[10, 11, 12], shape: None, ask: ask(false, 14, false), off: &[10, 12] },
        Row { case: "no ability: no group", cells: &[("Condition_Group", 10, 0)], listed: &[10], shape: None, ask: ask(false, 0, false), off: &[] },
        Row { case: "an ability of group 0: none", cells: &[("Condition_Group", 10, 0), ("Condition_Group", 13, 0)], listed: &[10, 13], shape: None, ask: ask(false, 13, false), off: &[] },
        Row { case: "an ability with no row: none", cells: &[("Condition_Group", 10, 7)], listed: &[10], shape: None, ask: ask(false, 99, false), off: &[] },
        Row { case: "a shape held: every mode but its own", cells: &[], listed: &[21, 20, 22], shape: Some(20), ask: ask(false, 0, true), off: &[21, 22] },
        Row { case: "no shape held: none", cells: &[], listed: &[21, 20, 22], shape: None, ask: ask(false, 0, true), off: &[] },
        Row { case: "a shape held, not asked: none", cells: &[], listed: &[21, 20, 22], shape: Some(20), ask: ask(false, 0, false), off: &[] },
        Row { case: "all three hold: one switch-off", cells: &[("AutoCancel", 40, 1), ("Condition_Group", 40, 7), ("Condition_Group", 41, 7)], listed: &[40], shape: Some(42), ask: ask(true, 41, true), off: &[40] },
    ];
    for row in rows {
        let (mut w, mut scripts, c) = moded(row.listed, answers_nothing());
        doing_wait(&mut w, c);
        if let Some(ability) = row.shape {
            give_effect(&mut w, c, shape(ability));
        }
        let rows = walk_rows(row.cells, row.listed);
        assert_eq!(
            asked_off(&mut w, &rows, &mut scripts, c, row.ask),
            row.off,
            "{}",
            row.case
        );
    }
}

/// When the engine checks for a shape, the modal list shall immediately spare the ability of the first shapechange
/// effect that is valid, not instant, innate or death-long, and has an ability. [CheckModalAbilities 0x0071DEE0: the
/// break at 0x0071DFA9; EffectsHolder::GetAbilityEffects 0x00A64FA0, CollectEffects 0x00A64D80]
#[test]
fn the_shape_spared_is_the_first_shapechange_the_effects_keep() {
    use crate::game::effects::{DURATION_DEATH, DURATION_INNATE, DURATION_INSTANT};
    let listed = [30, 31, 32, 33, 34, 35];
    let (mut w, mut scripts, c) = moded(&listed, answers_nothing());
    doing_wait(&mut w, c);
    let lasting = |ability, duration_type| EffectData {
        duration_type,
        ..shape(ability)
    };
    let invalid = EffectData {
        invalid: true,
        ..shape(33)
    };
    let effects = [
        shape(0),
        lasting(30, DURATION_INSTANT),
        lasting(31, DURATION_INNATE),
        lasting(32, DURATION_DEATH),
        invalid,
        shape(34),
        shape(35),
    ];
    for effect in effects {
        give_effect(&mut w, c, effect);
    }
    let rows = walk_rows(&[], &listed);
    assert_eq!(
        asked_off(&mut w, &rows, &mut scripts, c, ask(false, 0, true)),
        [30, 31, 32, 33, 35]
    );
}

/// If a mode's row lacks the AutoCancel or Condition_Group the check reads, then the modal list shall take that
/// column's value from the mode before it in the walk (0 for the first). [CheckModalAbilities 0x0071DEE0: the locals
/// set to 0 at 0x0071DFEC and 0x0071DFF0, a miss writing nothing]
#[test]
fn a_missing_column_keeps_the_value_read_for_the_mode_before() {
    struct Row {
        case: &'static str,
        cells: &'static [(&'static str, i32, i32)],
        listed: &'static [i32],
        ask: Ask,
        off: &'static [i32],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "AutoCancel: 52 takes 51's 1, 54 takes 53's 0", cells: &[("AutoCancel", 51, 1), ("AutoCancel", 53, 0)], listed: &[50, 51, 52, 53, 54], ask: ask(true, 0, false), off: &[51, 52] },
        Row { case: "Condition_Group: 64 takes 61's 7, 65 takes 63's 8", cells: &[("Condition_Group", 60, 7), ("Condition_Group", 61, 7), ("Condition_Group", 63, 8)], listed: &[62, 61, 64, 63, 65], ask: ask(false, 60, false), off: &[61, 64] },
    ];
    for row in rows {
        let (mut w, mut scripts, c) = moded(row.listed, answers_nothing());
        doing_wait(&mut w, c);
        let rows = walk_rows(row.cells, row.listed);
        assert_eq!(
            asked_off(&mut w, &rows, &mut scripts, c, row.ask),
            row.off,
            "{}",
            row.case
        );
    }
}

/// When the engine checks a creature's modes, the modal list shall walk them in this order: by index in switch-on
/// order, the size read each step, so one the script unlists passes over the next. [CheckModalAbilities 0x0071DEE0: the
/// size read at 0x0071E0AB, the call 0x0071E0A1 then the index's step 0x0071E0A8]
#[test]
fn the_check_walks_in_switch_on_order_and_passes_over_the_mode_after_one_unlisted() {
    struct Row {
        case: &'static str,
        cells: &'static [(&'static str, i32, i32)],
        listed: &'static [i32],
        ask: Ask,
        after: &'static [i32],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "1 goes, 2 slides to its index and is passed over", cells: &[("AutoCancel", 1, 1), ("AutoCancel", 2, 1), ("AutoCancel", 3, 0)], listed: &[1, 2, 3], ask: ask(true, 0, false), after: &[2, 3] },
        Row { case: "the next check takes 2", cells: &[("AutoCancel", 2, 1), ("AutoCancel", 3, 0)], listed: &[2, 3], ask: ask(true, 0, false), after: &[3] },
        Row { case: "the spider first on goes, the bear of its group is passed over", cells: &[("Condition_Group", SPIDER, FORMS), ("Condition_Group", BEAR, FORMS)], listed: &[SPIDER, BEAR], ask: ask(false, BEAR, false), after: &[BEAR] },
    ];
    for row in rows {
        let (mut w, mut scripts, c) = moded(row.listed, switches_off());
        check(&mut w, &walk_rows(row.cells, &[]), &mut scripts, c, row.ask);
        assert_eq!(modes(&w, c), row.after, "{}", row.case);
    }
}

/// If the object checked is not a creature, then the modal list shall never walk its modes: none asked off, no event,
/// nothing queued. [CheckModalAbilities 0x0071DEE0: the stats are a creature's]
#[test]
fn the_check_walks_nothing_but_a_creature() {
    let (mut w, area) = world();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    with_script(&mut w, p, MODE_CORE);
    in_modes(&mut w, p, &[1]);
    let mut scripts = Scripts::default().with(switches_off());
    check(
        &mut w,
        &walk_rows(&[("AutoCancel", 1, 1)], &[1]),
        &mut scripts,
        p,
        ask(true, 0, false),
    );
    assert!(modes(&w, p).is_empty());
    assert_eq!(
        local_int(&w, p, "i1"),
        Some(0),
        "no event: the declared value as it was"
    );
    assert!(queued(&w, p).is_empty() && trees_off_at_once(&mut w, p).is_empty());
}

/// When a use-ability command is queued on a creature, the modal list shall ask off the modes of its Condition_Group
/// before the queueing returns, the player's order included. [CCObject::QueueCommand 0x0073CD10: CheckModalAbilities(0,
/// ability, 0) at 0x0073CEF3]
#[test]
fn a_queued_use_asks_off_the_modes_of_its_group_inside_the_queueing() {
    struct Row {
        case: &'static str,
        ability: i32,
        by_order: bool,
        after: &'static [i32],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the bear's group: the spider off", ability: BEAR, by_order: false, after: &[OTHER] },
        Row { case: "an ability of no group: none", ability: PLAIN, by_order: false, after: &[SPIDER, OTHER] },
        Row { case: "the player's order: the spider off before the order returns", ability: BEAR, by_order: true, after: &[OTHER] },
    ];
    let mode_rows = mode_rows();
    for row in rows {
        let (mut w, mut scripts, c) = moded(&[SPIDER, OTHER], switches_off());
        if row.by_order {
            assert!(
                order_command(&mut w, &mode_rows, &mut scripts, c, use_on_self(row.ability, c)),
                "{}",
                row.case
            );
        } else {
            let installed: &'static TableRows = Box::leak(Box::new(mode_rows.clone()));
            crate::test_support::install_scripts(&mut w, scripts, Some(installed));
            w.add_command(c, use_on_self(row.ability, c));
        }
        assert_eq!(modes(&w, c), row.after, "{}", row.case);
    }
}

/// When a move or an approach begins, the modal list shall immediately ask off the modes whose AutoCancel has bit 0.
/// [the movement sub-actions' CheckModalAbilities(1, 0, 0): 0x007A8E06, 0x007A9B96, 0x007AA4AB, 0x007AA786]
#[test]
fn setting_off_to_move_asks_off_the_auto_cancel_modes() {
    let (mut w, mut scripts, c) = moded(&[PLAIN, OTHER], switches_off());
    rule_in(&mut w, &mode_rows(), Some(&mut scripts), |f| {
        crate::game::combat::modal::cancel_auto_modals(&mut f.game, c);
    });
    assert_eq!(modes(&w, c), [OTHER]);
}

/// When a script changes a shapechanged creature's appearance (its row or its gender), the modal list shall immediately
/// ask off every mode but the shape's; the appearance it has asks nothing. [CCCreature::SetAppearance 0x006C1400:
/// CheckModalAbilities(0, 0, 1) at 0x006C1591, the changed test 0x006C1475; SETAPPEARANCETYPE 0x00674C80;
/// SetCreatureGender's call at 0x0065A562]
#[test]
fn a_changed_appearance_asks_off_every_mode_but_the_shapes() {
    struct Row {
        case: &'static str,
        first_row: Option<i32>,
        command: u16,
        value: i32,
        shape_valid: bool,
        after: &'static [i32],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "another row", first_row: None, command: SET_APPEARANCE_TYPE, value: ANOTHER_ROW, shape_valid: true, after: &[BEAR] },
        Row { case: "the row it has: no change, no check", first_row: None, command: SET_APPEARANCE_TYPE, value: MADE_AS, shape_valid: true, after: &[BEAR, OTHER] },
        Row { case: "another gender", first_row: None, command: SET_CREATURE_GENDER, value: 2, shape_valid: true, after: &[BEAR] },
        Row { case: "the gender it has", first_row: None, command: SET_CREATURE_GENDER, value: 0, shape_valid: true, after: &[BEAR, OTHER] },
        Row { case: "back to itself with the shape invalid, as in its removal: no shape, none", first_row: Some(ANOTHER_ROW), command: SET_APPEARANCE_TYPE, value: -1, shape_valid: false, after: &[BEAR, OTHER] },
    ];
    let mode_rows = mode_rows();
    for row in rows {
        let (mut w, mut scripts, c) = moded(&[BEAR, OTHER], switches_off());
        if let Some(first) = row.first_row {
            run_in(
                &mut w,
                &mode_rows,
                Some(&mut scripts),
                c,
                SET_APPEARANCE_TYPE,
                &[O(c), I(first), I(0)],
            );
        }
        let held = EffectData {
            invalid: !row.shape_valid,
            ..shape(BEAR)
        };
        give_effect(&mut w, c, held);
        let args: &[Value] = if row.command == SET_APPEARANCE_TYPE {
            &[O(c), I(row.value), I(0)]
        } else {
            &[O(c), I(row.value)]
        };
        run_in(&mut w, &mode_rows, Some(&mut scripts), c, row.command, args);
        assert_eq!(modes(&w, c), row.after, "{}", row.case);
    }
}
