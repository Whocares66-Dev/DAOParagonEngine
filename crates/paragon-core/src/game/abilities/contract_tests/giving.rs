//! The abilities' requirements: an ability given and an ability taken (`CCCreatureStats::AddAbility` 0x0071EAC0,
//! `RemoveAbility` 0x0071EF00), as the scripts' HasAbility, AddAbility and RemoveAbility (`ScriptCommand::
//! HasAddOrRemoveAbility` 0x00669AB0), character creation's clearing of a list and the party's pack ask them.

use super::*;
use crate::scripting::commands::names::CHAR_GEN_CLEAR_ABILITY_LIST;

/// [`rows`] with TOUGH and SPELL of GUIType 5, whose guitypes BlendTree is "tree_a".
fn tree_rows() -> TableRows {
    rows()
        .int(abi_base::ID, "GUIType", TOUGH, 5)
        .int(abi_base::ID, "GUIType", SPELL, 5)
        .text(111, "BlendTree", 5, "tree_a")
}

/// What a case gives an ability to, or asks of.
#[derive(Clone, Copy)]
enum Holder {
    Creature,
    Placeable,
    NoObject,
}

/// The object of `holder` in a fresh world's area.
fn holder_in(w: &mut World, area: u32, holder: Holder) -> u32 {
    match holder {
        Holder::Creature => creature(w, area),
        Holder::Placeable => placeable(w, area),
        Holder::NoObject => OBJECT_INVALID,
    }
}

/// When a script asks HasAbility, the abilities shall immediately push one int: 1 for an ability above 0 with an
/// abi_base row that the creature holds, else 0. [`HasAddOrRemoveAbility` 0x00669AB0: 0x00669B57, 0x00669B5F,
/// 0x00669B67, 0x00669C21..0x00669C4F; `HasAbility` 0x0071BEC0; the stats' empty vectors 0x0071E940 at 0x0071EA6D]
#[test]
fn has_ability_answers_1_only_for_a_held_ability_with_a_row() {
    struct Case {
        name: &'static str,
        holder: Holder,
        listed: Option<i32>,
        asked: i32,
        answer: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a creature just made holds none", holder: Holder::Creature, listed: None, asked: TOUGH, answer: 0 },
        Case { name: "held", holder: Holder::Creature, listed: Some(TOUGH), asked: TOUGH, answer: 1 },
        Case { name: "another held", holder: Holder::Creature, listed: Some(TOUGH), asked: SPELL, answer: 0 },
        Case { name: "0 in the list", holder: Holder::Creature, listed: Some(0), asked: 0, answer: 0 },
        Case { name: "a negative id in the list", holder: Holder::Creature, listed: Some(-5), asked: -5, answer: 0 },
        Case { name: "no abi_base row, in the list", holder: Holder::Creature, listed: Some(NO_ROW), asked: NO_ROW, answer: 0 },
        Case { name: "a placeable's list", holder: Holder::Placeable, listed: Some(TOUGH), asked: TOUGH, answer: 0 },
        Case { name: "no object", holder: Holder::NoObject, listed: None, asked: TOUGH, answer: 0 },
    ];
    for c in cases {
        let (mut w, area) = world();
        let o = holder_in(&mut w, area, c.holder);
        if let Some(a) = c.listed {
            listed(&mut w, o, AbilityType::Talent, a);
        }
        assert_eq!(
            run(&mut w, HAS_ABILITY, &[O(o), I(c.asked)]),
            [I(c.answer)],
            "{}",
            c.name
        );
    }
}

/// When a script gives a creature an ability of table type 1 to 3 it does not hold, the abilities shall immediately
/// append it last to its type's list, pushing nothing; one held changes nothing. [`HasAddOrRemoveAbility` 0x00669AB0:
/// 0x00669BCB, 0x00669BA7; `AddAbility` 0x0071EAC0: 0x00719990, 0x0071EB21, the append 0x0076B540]
#[test]
fn an_ability_given_is_last_in_its_types_list() {
    use AbilityType::{Skill, Spell, Talent};
    struct Case {
        name: &'static str,
        given: &'static [i32],
        taken: &'static [i32],
        then: &'static [i32],
        list: AbilityType,
        after: &'static [i32],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a talent after a talent", given: &[PLAIN_TALENT, TOUGH], taken: &[], then: &[], list: Talent, after: &[PLAIN_TALENT, TOUGH] },
        Case { name: "a spell in the spells", given: &[TOUGH, SPELL], taken: &[], then: &[], list: Spell, after: &[SPELL] },
        Case { name: "a skill in the skills", given: &[SKILL, TOUGH], taken: &[], then: &[], list: Skill, after: &[SKILL] },
        Case { name: "given twice: one entry", given: &[TOUGH, TOUGH], taken: &[], then: &[], list: Talent, after: &[TOUGH] },
        Case { name: "given back: last, not its old place", given: &[TOUGH, PLAIN_TALENT], taken: &[TOUGH], then: &[TOUGH], list: Talent, after: &[PLAIN_TALENT, TOUGH] },
    ];
    for c in cases {
        let (mut w, c_) = scene();
        for &a in c.given {
            assert!(
                run(&mut w, ADD_ABILITY, &[O(c_), I(a), I(0)]).is_empty(),
                "{}: AddAbility pushes nothing",
                c.name
            );
        }
        for &a in c.taken {
            assert!(
                run(&mut w, REMOVE_ABILITY, &[O(c_), I(a)]).is_empty(),
                "{}: RemoveAbility pushes nothing",
                c.name
            );
        }
        for &a in c.then {
            give(&mut w, c_, a);
        }
        assert_eq!(held(&w, c_, c.list), c.after, "{}", c.name);
        assert!(has(&mut w, c_, *c.after.last().unwrap()), "{}", c.name);
    }
}

/// If a script gives an ability not above 0, one with no abi_base row, of type 0 or 4, or gives one to a non-creature,
/// then the abilities shall never hold it. [`HasAddOrRemoveAbility` 0x00669AB0: 0x00669B57..0x00669B67, 0x00669BB8;
/// `AddAbility` 0x0071EAC0: 0x0071EB07]
#[test]
fn an_ability_the_command_may_not_give_is_never_held() {
    struct Case {
        name: &'static str,
        holder: Holder,
        ability: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "0", holder: Holder::Creature, ability: 0 },
        Case { name: "a negative id", holder: Holder::Creature, ability: -3 },
        Case { name: "no abi_base row", holder: Holder::Creature, ability: NO_ROW },
        Case { name: "type 0", holder: Holder::Creature, ability: UNTYPED },
        Case { name: "an item's (type 4)", holder: Holder::Creature, ability: POTION },
        Case { name: "a placeable", holder: Holder::Placeable, ability: TOUGH },
    ];
    for c in cases {
        let (mut w, area) = world();
        let o = holder_in(&mut w, area, c.holder);
        run(&mut w, ADD_ABILITY, &[O(o), I(c.ability), I(1)]);
        assert!(in_order(&w, o).is_empty(), "{}", c.name);
        assert!(alerts(&mut w).is_empty(), "{}: no banner", c.name);
    }
}

/// If a pop of HasAbility's, AddAbility's or RemoveAbility's object, ability or third int fails, then the abilities
/// shall immediately fail the script, giving nothing. [`HasAddOrRemoveAbility` 0x00669AB0: 0x00669ACD, 0x00669ACF,
/// 0x00669AF4, 0x00669B17]
#[test]
fn a_failed_pop_fails_the_script_and_gives_nothing() {
    let (mut w, c) = scene();
    #[rustfmt::skip]
    let cases: [(&str, u16, Vec<Value>); 4] = [
        ("an int for the object", ADD_ABILITY, vec![I(1), I(TOUGH), I(0)]),
        ("a float for the ability", ADD_ABILITY, vec![O(c), F(10.0), I(0)]),
        ("a float for the third int", ADD_ABILITY, vec![O(c), I(TOUGH), F(0.0)]),
        ("HasAbility's ability a float", HAS_ABILITY, vec![O(c), F(10.0)]),
    ];
    for (name, command, args) in cases {
        assert!(attempt(&mut w, &rows(), command, &args).is_err(), "{name}");
        assert!(in_order(&w, c).is_empty(), "{name}");
    }
}

/// When AddAbility's third int is set and the creature is in the party's pool, the abilities shall immediately queue
/// the interface one ability alert, after the add. [`HasAddOrRemoveAbility` 0x00669AB0: 0x00669BD0, `IsInPartyPool`
/// 0x006316F0 at 0x00669BE9, `AddUberAbilityAlert` 0x006291C0 at 0x00669C12]
#[test]
fn an_ability_given_to_a_pool_member_when_asked_alerts_the_interface() {
    use crate::gui::AlertRequest::UberAbility;
    struct Case {
        name: &'static str,
        to_hero: bool,
        flag: i32,
        repeat: usize,
        alerts: usize,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the hero, asked", to_hero: true, flag: 1, repeat: 1, alerts: 1 },
        Case { name: "the hero, asked again for one held", to_hero: true, flag: 1, repeat: 2, alerts: 2 },
        Case { name: "the hero, not asked", to_hero: true, flag: 0, repeat: 1, alerts: 0 },
        Case { name: "outside the pool, asked: given all the same", to_hero: false, flag: 1, repeat: 1, alerts: 0 },
    ];
    for c in cases {
        let (mut w, area) = world();
        let o = if c.to_hero { w.hero() } else { creature(&mut w, area) };
        let mut seen = Vec::new();
        for _ in 0..c.repeat {
            run(&mut w, ADD_ABILITY, &[O(o), I(SPELL), I(c.flag)]);
            seen.extend(alerts(&mut w));
        }
        assert_eq!(seen.len(), c.alerts, "{}: {seen:?}", c.name);
        let each = seen
            .iter()
            .all(|a| matches!(a, UberAbility { creature, ability: SPELL, kind: 2, .. } if *creature == o));
        assert!(each, "{}: {seen:?}", c.name);
        assert!(has(&mut w, o, SPELL), "{}", c.name);
    }
}

/// When a script takes an ability a creature holds, of type 1 to 3, the abilities shall immediately take it out of its
/// list, the others keeping their order, HasAbility answering 0; anything else stays. [`HasAddOrRemoveAbility`
/// 0x00669AB0: 0x00669B8D, 0x00669BA2; `RemoveAbility` 0x0071EF00: 0x0071EF5B, the erase 0x0071EFD5
/// (`VectorRemoveValue` 0x004E9640)]
#[test]
fn an_ability_taken_leaves_its_list_and_the_rest_in_order() {
    struct Case {
        name: &'static str,
        holder: Holder,
        listed: &'static [i32],
        taken: i32,
        after: &'static [i32],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a held talent", holder: Holder::Creature, listed: &[TOUGH, PLAIN_TALENT, MODE], taken: PLAIN_TALENT, after: &[TOUGH, MODE] },
        Case { name: "not held: nothing", holder: Holder::Creature, listed: &[TOUGH], taken: PLAIN_TALENT, after: &[TOUGH] },
        Case { name: "an item's ability stays", holder: Holder::Creature, listed: &[POTION], taken: POTION, after: &[POTION] },
        Case { name: "no abi_base row stays", holder: Holder::Creature, listed: &[NO_ROW], taken: NO_ROW, after: &[NO_ROW] },
        Case { name: "0 stays", holder: Holder::Creature, listed: &[0], taken: 0, after: &[0] },
        Case { name: "a negative id stays", holder: Holder::Creature, listed: &[-2], taken: -2, after: &[-2] },
        Case { name: "a placeable's stays", holder: Holder::Placeable, listed: &[TOUGH], taken: TOUGH, after: &[TOUGH] },
    ];
    for c in cases {
        let (mut w, area) = world();
        let o = holder_in(&mut w, area, c.holder);
        for &a in c.listed {
            listed(&mut w, o, AbilityType::Talent, a);
        }
        take(&mut w, o, c.taken);
        assert_eq!(in_order(&w, o), c.after, "{}", c.name);
    }
    let (mut w, c) = scene();
    give(&mut w, c, TOUGH);
    take(&mut w, c, TOUGH);
    assert!(!has(&mut w, c, TOUGH), "HasAbility after");
}

/// When an ability a creature holds is taken, the abilities shall immediately drop every queued use-ability command of
/// it, the others keeping their order; one not held drops none. [`RemoveAbility` 0x0071EF00: 0x0071EF5B, 0x0071F12C
/// (`RemoveQueuedAbilityCommands` 0x0071E0D0)]
#[test]
fn an_ability_taken_drops_its_queued_uses() {
    struct Case {
        name: &'static str,
        taken: i32,
        after: &'static [i32],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a held ability's uses go", taken: TOUGH, after: &[SPELL, SKILL] },
        Case { name: "not held: every use stays", taken: PLAIN_TALENT, after: &[TOUGH, SPELL, TOUGH, SKILL] },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        give(&mut w, cr, TOUGH);
        give(&mut w, cr, SPELL);
        for a in [TOUGH, SPELL, TOUGH, SKILL] {
            queue_use(&mut w, cr, a);
        }
        take(&mut w, cr, c.taken);
        assert_eq!(queued_uses(&w, cr), c.after, "{}", c.name);
    }
}

/// When a script takes an ability a creature holds, the abilities shall immediately empty the current quickbar's slots
/// of it, its slots on another bar and the other abilities' slots kept; one not held empties none.
/// [`RemoveAbility` 0x0071EF00 mode 3: `PartyData::RemoveAbility` 0x0062CF60, `RemoveQuickslotsFor` 0x0062BFA0]
#[test]
fn an_ability_taken_leaves_the_current_bar() {
    struct Case {
        name: &'static str,
        taken: i32,
        tough: &'static [(i32, i32)],
        spell: &'static [(i32, i32)],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "held: the current bar's slots emptied", taken: TOUGH, tough: &[(3, 0)], spell: &[(0, 1)] },
        Case { name: "not held: nothing", taken: PLAIN_TALENT, tough: &[(0, 0), (0, 2), (3, 0)], spell: &[(0, 1)] },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        give(&mut w, cr, TOUGH);
        give(&mut w, cr, SPELL);
        on_bars(
            &mut w,
            cr,
            &[((0, 0), TOUGH), ((0, 2), TOUGH), ((0, 1), SPELL), ((3, 0), TOUGH)],
        );
        take(&mut w, cr, c.taken);
        assert_eq!(slots_of(&w, cr, TOUGH), c.tough, "{}", c.name);
        assert_eq!(slots_of(&w, cr, SPELL), c.spell, "{}", c.name);
    }
}

/// When abilities sharing an animation tree are given and taken, the abilities shall immediately ask the host in this
/// order: the tree applied for the first that wants it, removed with the last. [`AddAbility` 0x0071EAC0 and
/// `RemoveAbility` 0x0071EF00, the counts by name (stats +0x108); `CCCreature::ApplyAnimationTree` 0x006B5B30]
#[test]
fn a_shared_tree_is_applied_with_the_first_and_removed_with_the_last() {
    use crate::world::properties::TreeOrder::Apply;
    let tree = |kind| Apply {
        kind,
        name: "tree_a".to_owned(),
    };
    let (mut w, c) = scene();
    let rows = tree_rows();
    let mut steps = Vec::new();
    for (command, ability) in [
        (ADD_ABILITY, TOUGH),
        (ADD_ABILITY, SPELL),
        (REMOVE_ABILITY, TOUGH),
        (REMOVE_ABILITY, SPELL),
    ] {
        run_with(&mut w, &rows, OBJECT_INVALID, command, &[O(c), I(ability)]);
        steps.push(tree_orders(&w, c));
    }
    assert_eq!(steps[0], [tree(0)], "the first: applied");
    assert_eq!(steps[1], [tree(0)], "the second: counted");
    assert_eq!(steps[2], [tree(0)], "one still wants it");
    assert_eq!(steps[3], [tree(0), tree(2)], "the last: removed");
    let (mut w, c) = scene();
    for _ in 0..2 {
        run_with(&mut w, &rows, OBJECT_INVALID, ADD_ABILITY, &[O(c), I(TOUGH)]);
    }
    assert_eq!(tree_orders(&w, c), [tree(0)], "given again while held: not asked again");
}

/// When a creature's model is built anew, the abilities shall immediately ask each tree its held abilities ask for
/// applied (kind 0), once each and in name order, none for an ability of no tree and none the last holder took off.
/// [`ReapplyAnimationTrees` 0x0071C990: the walk 0x0071C9B0..0x0071C9F6, `ApplyAnimationTree(0, name, 0)` at
/// 0x0071C9CE; `BuildModel` 0x006BDC70; an empty name 0x006B5B3E]
#[test]
fn a_new_model_asks_each_held_tree_again() {
    use crate::world::properties::TreeOrder::Apply;
    let apply = |name: &str| Apply {
        kind: crate::animation::trees::APPLY,
        name: name.to_owned(),
    };
    let rows = tree_rows()
        .int(abi_base::ID, "GUIType", SKILL, 6)
        .text(111, "BlendTree", 6, "tree_0");
    let (mut w, c) = scene();
    let orders = |w: &World| w.abilities(c).unwrap().reapply_tree_orders().collect::<Vec<_>>();
    for ability in [TOUGH, SPELL, SKILL, PLAIN_TALENT] {
        run_with(&mut w, &rows, OBJECT_INVALID, ADD_ABILITY, &[O(c), I(ability)]);
    }
    assert_eq!(orders(&w), [apply("tree_0"), apply("tree_a")]);
    run_with(&mut w, &rows, OBJECT_INVALID, REMOVE_ABILITY, &[O(c), I(TOUGH)]);
    assert_eq!(orders(&w), [apply("tree_0"), apply("tree_a")], "one still wants tree_a");
    run_with(&mut w, &rows, OBJECT_INVALID, REMOVE_ABILITY, &[O(c), I(SPELL)]);
    assert_eq!(orders(&w), [apply("tree_0")], "the last holder took it off");
}

/// When character creation clears a kind of list (1 to 3, or 0 for all three), the abilities shall immediately take
/// every ability of those lists, the item abilities kept; another kind takes none. [`CharGen_ClearAbilityList`
/// 0x0066A0D0; `ForScript_CharGen_ClearAbilityList` 0x0071F160: 0x0071F18B, `RemoveAbility` at 0x0071F1D0]
#[test]
fn character_creation_clears_the_lists_asked() {
    struct Case {
        name: &'static str,
        kind: Option<i32>,
        after: &'static [i32],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "talents", kind: Some(1), after: &[SPELL, SKILL, POTION] },
        Case { name: "spells", kind: Some(2), after: &[TOUGH, SKILL, POTION] },
        Case { name: "skills", kind: Some(3), after: &[TOUGH, SPELL, POTION] },
        Case { name: "a kind past 3: none", kind: Some(4), after: &[TOUGH, SPELL, SKILL, POTION] },
        Case { name: "no kind (0): all three, not the items'", kind: None, after: &[POTION] },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        for (kind, a) in [
            (AbilityType::Talent, TOUGH),
            (AbilityType::Spell, SPELL),
            (AbilityType::Skill, SKILL),
            (AbilityType::Item, POTION),
        ] {
            listed(&mut w, cr, kind, a);
        }
        match c.kind {
            Some(k) => run(&mut w, CHAR_GEN_CLEAR_ABILITY_LIST, &[O(cr), I(k)]),
            None => run(&mut w, CHAR_GEN_CLEAR_ABILITY_LIST, &[O(cr)]),
        };
        assert_eq!(in_order(&w, cr), c.after, "{}", c.name);
    }
}

/// When the party gives a creature an item's ability with its item, the abilities shall immediately hold it and queue
/// ABILITY_ACQUIRED (73) to it once, ints 1 and the ability. [`AddAbility` 0x0071EAC0: 0x0071EB21, 0x0071EC77; the
/// event 0x0071A450]
#[test]
fn an_items_ability_is_held_and_told_once() {
    let (mut w, c) = scene();
    let potion = item(&mut w, "pot", 0);
    give_with_item(&mut w, c, POTION, potion);
    let (to, queued) = w
        .pending_events()
        .into_iter()
        .find(|(_, q)| q.event.kind == ABILITY_ACQUIRED)
        .unwrap();
    assert_eq!((to, queued.event.creator, queued.event.target), (c, c, OBJECT_INVALID));
    let first = told_of(&mut w, ABILITY_ACQUIRED);
    give_with_item(&mut w, c, POTION, potion);
    let second = told_of(&mut w, ABILITY_ACQUIRED);
    assert_eq!(first, [(c, vec![1, POTION])]);
    assert!(second.is_empty());
    assert_eq!(held(&w, c, AbilityType::Item), [POTION]);
    take(&mut w, c, POTION);
    assert_eq!(
        held(&w, c, AbilityType::Item),
        [POTION],
        "the scripts' RemoveAbility refuses it"
    );
}
