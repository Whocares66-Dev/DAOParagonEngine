//! The use-ability command's requirements: the conjure as the engine runs it (`CSSubActionHandler::Conjure`
//! 0x007A66A0), the use step's checks before CAST_START and its impact (`CSSubActionHandler::UseAbility` 0x007A7440),
//! the aim's sight (`QueueAimFireIfSeen` 0x007A4DD0) and a failed use's conjure removal (`UseAbilityEnd` 0x00746BA0).

use super::*;
use crate::game::carrier::recorded::Recorded;
use crate::game::cast::use_ability::{CastPhase, Casting, remove_conjure_visual};
use crate::game::combat::CastRecord;
use crate::game::combat::ability::{DISABLED, NOT_A_CREATURE, cast_impact, cast_start, conjure_first_run};
use crate::game::combat::attack::FAILED;
use crate::game::commands::INVALID_DATA;
use crate::game::effects::engine_adds::add_conjure_effect;
use crate::game::effects::{FLAG_DISABLE_ITEMS, FLAG_DISABLE_SPELLS, FLAG_DISABLE_TALENTS};
use crate::game::party::membership::set_follower_state;

// The file's own situations.

/// A spell's conjure under way from 0 to 2 s, its caster's effects' flags `flags`, run again at `now`.
fn later_conjure(flags_held: i32, now: f32) -> (Answer, Recorded) {
    let mut world = World::default();
    let phase = CastPhase::Conjure;
    let (caster, _, mut state) = casting(&mut world, phase);
    state.row.ability_type = 2;
    state.row.conjure_anim = CONJURE_ANIM;
    flagged(&mut world, caster, flags_held, false);
    let mut host = Recorded {
        now,
        clips: [(CONJURE_ANIM, CONJURE_CLIP)].into_iter().collect(),
        ..Recorded::default()
    };
    // The following UseAbility step asks for a separate ability row. Stop at Conjure's answer.
    let answer = state.conjure_run(
        &mut world,
        &crate::game::NoTables,
        &mut host,
        caster,
        (now * 1000.0).round() as i32,
        &mut 2000,
    );
    (answer, host)
}

/// Whether the use left is still in its conjure.
fn conjuring(left: Option<&Casting>) -> bool {
    left.is_some_and(|s| matches!(s.phase, CastPhase::Conjure))
}

/// When a use asks its aim, the use-ability command shall immediately queue the aim steps exactly when the sight ray is
/// clear: to the target ignoring it, or with no target to the point ignoring nothing. [QueueAimFireIfSeen 0x007A4DD0:
/// Combat::LineOfSight 0x007A4E0E..0x007A4E1A, LineOfSightToPoint 0x007A4E24..0x007A4E28]
#[test]
fn the_aim_is_queued_only_where_its_target_or_point_is_seen() {
    struct Row {
        case: &'static str,
        target: u32,
        clear: SightOf,
        aims: bool,
    }

    use crate::game::combat::ability::queue_aim_fire_if_seen;
    use crate::game::combat::attack::line_of_sight::{NO_IGNORE, attack_sight_ray, point_sight_ray};
    let (mut w, area) = world();
    let me = living(&mut w, area);
    let foe = living(&mut w, area);
    placed_at(&mut w, foe, Vec3::new(4.0, 0.0, 0.0));
    let point = Vec3::new(0.0, 9.0, 0.0);
    let to_foe = rule_with(&mut w, &TableRows::default(), |f| {
        attack_sight_ray(&mut f.game, me, foe)
    })
    .unwrap()
    .end;
    let to_point = point_sight_ray(&w, me, point).unwrap().end;
    #[rustfmt::skip]
    let rows = [
        Row { case: "a target seen", target: foe, clear: SightOf { ignore: foe, end: to_foe }, aims: true },
        Row { case: "a target: the point's ray is not asked", target: foe, clear: SightOf { ignore: foe, end: point }, aims: false },
        Row { case: "no target, the point seen", target: OBJECT_INVALID, clear: SightOf { ignore: NO_IGNORE, end: to_point }, aims: true },
        Row { case: "no target, another ray clear", target: OBJECT_INVALID, clear: SightOf { ignore: NO_IGNORE, end: Vec3::new(1.0, 1.0, 1.0) }, aims: false },
    ];
    for row in rows {
        let aims = rule_on(&mut w, Some(&row.clear), None, |f| {
            queue_aim_fire_if_seen(&mut f.game, me, row.target, point)
        });
        assert_eq!(aims, row.aims, "{}", row.case);
    }
}

/// When a conjure first runs, the use-ability command shall immediately answer, in this order: -3 for no creature, -8
/// for the type disabled, done with its effect held for no ConjureAnim, else started. [Conjure 0x007A66A0: 0x007A66B4,
/// 0x007A66DA, 0x007A6709, 0x007A671B]
#[test]
fn a_conjures_first_run_answers_in_order() {
    /// What owns the conjure.
    #[derive(Clone, Copy, Debug)]
    enum Owner {
        Creature,
        Placeable,
        Gone,
    }
    struct Row {
        case: &'static str,
        owner: Owner,
        flags: i32,
        ability_type: i32,
        anim: i32,
        answer: Result<bool, i32>,
        held_after: Option<bool>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a placeable: -3", owner: Owner::Placeable, flags: 0, ability_type: 2, anim: CONJURE_ANIM, answer: Err(NOT_A_CREATURE), held_after: None },
        Row { case: "a creature gone: -3", owner: Owner::Gone, flags: 0, ability_type: 2, anim: CONJURE_ANIM, answer: Err(NOT_A_CREATURE), held_after: None },
        Row { case: "a spell, spells disabled: -8", owner: Owner::Creature, flags: FLAG_DISABLE_SPELLS, ability_type: 2, anim: CONJURE_ANIM, answer: Err(DISABLED), held_after: Some(true) },
        Row { case: "a talent, spells disabled: another type's bit", owner: Owner::Creature, flags: FLAG_DISABLE_SPELLS, ability_type: 1, anim: CONJURE_ANIM, answer: Ok(true), held_after: Some(false) },
        Row { case: "no ConjureAnim: done, its effect held", owner: Owner::Creature, flags: 0, ability_type: 2, anim: 0, answer: Ok(false), held_after: Some(true) },
        Row { case: "a ConjureAnim: started, its effect started", owner: Owner::Creature, flags: 0, ability_type: 2, anim: CONJURE_ANIM, answer: Ok(true), held_after: Some(false) },
    ];
    let rows_used = use_rows();
    for row in rows {
        let (mut w, area) = world();
        let c = living(&mut w, area);
        let id = rule_with(&mut w, &rows_used, |f| {
            add_conjure_effect(&mut f.game, c, 12, USE_SPELL, 1500)
        });
        flagged(&mut w, c, row.flags, false);
        let owner = match row.owner {
            Owner::Creature => c,
            Owner::Placeable => placeable(&mut w, area),
            Owner::Gone => {
                let gone = living(&mut w, area);
                w.destroy(gone);
                gone
            }
        };
        let id = if matches!(row.owner, Owner::Creature) { id } else { 0 };
        let answer = conjure_first_run(&mut w, &USE_ROWS, owner, row.ability_type, row.anim, id);
        assert_eq!(answer, row.answer, "{}", row.case);
        if let Some(held) = row.held_after {
            assert_eq!(conjure_effect(&w, c, id).map(|e| e.3), Some(held), "{}", row.case);
        }
    }
    let (left, host, world, caster) = first_conjure(CONJURE_ANIM, 0.5, 1.0, |w, c, _| {
        flagged(w, c, FLAG_DISABLE_SPELLS, false);
    });
    assert!(
        left.is_none() && world.command_ends(caster).last().is_some_and(|e| e.status == DISABLED),
        "disabled: the use ends -8"
    );
    assert!(
        !host.asked.contains(&"drop_walk") && host.speeds.is_empty(),
        "before the walk is dropped or a clip played"
    );
}

/// When a conjure with a ConjureAnim and a time first runs, the use-ability command shall immediately start its held
/// effect, then in this order drop the walk, play the clip, set the weapons. [Conjure 0x007A66A0: StartHeldVisualEffect
/// 0x007A6721, DropWalk 0x007A6728, the clip 0x007A6742..0x007A676C, the weapon state 0x007A6780, the time 0x007A678C]
#[test]
fn a_conjure_drops_the_walk_plays_its_clip_then_sets_the_weapons() {
    let mut id = 0;
    let (left, host, world, caster) = first_conjure(CONJURE_ANIM, 0.5, 2.4, |w, c, s| {
        s.stance = Some(false);
        id = rule_with(w, &TableRows::default(), |f| {
            add_conjure_effect(&mut f.game, c, 12, 1, 1500)
        });
        s.conjure_effect = id;
    });
    let order: Vec<&str> = host
        .asked
        .iter()
        .copied()
        .filter(|a| ["drop_walk", "play_at", "overlay_stance"].contains(a))
        .collect();
    assert_eq!(order, ["drop_walk", "play_at", "overlay_stance"]);
    assert_eq!(host.speeds, [(CONJURE_ANIM, 2.4)], "at the step's speed");
    assert_eq!(
        conjure_effect(&world, caster, id).map(|e| e.3),
        Some(false),
        "its held effect started"
    );
    assert!(conjuring(left.as_ref()));
}

/// If a conjure has no ConjureAnim, then the use-ability command shall immediately be done with it, never dropping the
/// walk, playing a clip, setting the weapons or starting its effect. [Conjure 0x007A66A0: 0x007A6709]
#[test]
fn a_conjure_with_no_conjure_anim_starts_nothing() {
    let mut id = 0;
    let (left, host, world, caster) = first_conjure(0, 0.5, 1.0, |w, c, s| {
        s.stance = Some(true);
        id = rule_with(w, &TableRows::default(), |f| {
            add_conjure_effect(&mut f.game, c, 12, 1, 1500)
        });
        s.conjure_effect = id;
    });
    assert!(!host.asked.contains(&"drop_walk") && !host.asked.contains(&"overlay_stance"));
    assert!(host.speeds.is_empty());
    assert!(!conjuring(left.as_ref()), "done");
    assert!(
        conjure_effect(&world, caster, id).is_none_or(|e| e.3),
        "its held effect not started"
    );
}

/// When a conjure of 0 ms first runs, the use-ability command shall immediately play no clip and be done, its walk
/// still dropped and its weapons set. [Conjure 0x007A66A0: 0x007A6739, 0x007A6780, 0x007A67A2]
#[test]
fn a_conjure_of_no_time_plays_no_clip_and_is_done_at_once() {
    let (left, host, _, _) = first_conjure(CONJURE_ANIM, 0.0, 1.0, |_, _, s| s.stance = Some(true));
    assert!(host.speeds.is_empty(), "no clip");
    assert!(host.asked.contains(&"drop_walk") && host.asked.contains(&"overlay_stance"));
    assert!(!conjuring(left.as_ref()), "over in the run that began it");
}

/// When a conjure runs again, the use-ability command shall immediately answer in this order: -8 for the type disabled
/// since, done under 1 ms left, else going on; starting nothing again. [Conjure 0x007A66A0: 0x007A66DA before
/// 0x007A66F5, the flag set at 0x007A678F, RemainingMs < 1 at 0x007A67A2]
#[test]
fn a_conjures_later_run_fails_ends_or_goes_on_and_starts_nothing() {
    for (case, flags, now, expected) in [
        ("spells disabled since", FLAG_DISABLE_SPELLS, 1.0, Answer::Failed(-8)),
        ("another type's bit", FLAG_DISABLE_TALENTS, 1.0, Answer::GoingOn),
        ("time left", 0, 1.9, Answer::GoingOn),
        ("its time out", 0, 2.0, Answer::Done),
    ] {
        let (answer, host) = later_conjure(flags, now);
        assert_eq!(answer, expected, "{case}");
        assert!(
            !host.asked.contains(&"drop_walk") && !host.asked.contains(&"overlay_stance"),
            "{case}"
        );
        assert!(host.speeds.is_empty() && !host.played.contains(&CONJURE_ANIM), "{case}");
    }
}

/// When a use step first runs, the use-ability command shall immediately fail before CAST_START in this order: -3 no
/// creature, -1 no row, -8 type disabled, -1 Range 0 at a creature out of reach. [UseAbility 0x007A7440: 0x007A747A,
/// 0x007A74B6, 0x007A74DA, 0x007A74FE, 0x007A7507..0x007A7553; InStrikingReach 0x006A3DC0]
#[test]
fn the_use_step_fails_before_cast_start_in_order() {
    /// What the use is aimed at.
    #[derive(Clone, Copy, Debug)]
    enum At {
        Itself,
        Ground,
        Near,
        Far,
        FarLever,
    }
    struct Row {
        case: &'static str,
        owner_is_creature: bool,
        dead: bool,
        flags: i32,
        ability: i32,
        at: At,
        answer: Result<(), i32>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a placeable's: -3", owner_is_creature: false, dead: false, flags: 0, ability: USE_SPELL, at: At::Itself, answer: Err(INVALID_DATA) },
        Row { case: "a dead creature goes on", owner_is_creature: true, dead: true, flags: 0, ability: USE_SPELL, at: At::Itself, answer: Ok(()) },
        Row { case: "no row: -1, before the disabled test", owner_is_creature: true, dead: false, flags: FLAG_DISABLE_SPELLS, ability: 999, at: At::Itself, answer: Err(FAILED) },
        Row { case: "spells disabled: -8", owner_is_creature: true, dead: false, flags: FLAG_DISABLE_SPELLS, ability: USE_SPELL, at: At::Itself, answer: Err(DISABLED) },
        Row { case: "Range 0 at a far creature: -1", owner_is_creature: true, dead: false, flags: 0, ability: MELEE_SHIELD, at: At::Far, answer: Err(FAILED) },
        Row { case: "Range 0 disabled at a far creature: -8, not -1", owner_is_creature: true, dead: false, flags: FLAG_DISABLE_ITEMS, ability: ITEM_ABILITY, at: At::Far, answer: Err(DISABLED) },
        Row { case: "Range 0 at a near creature", owner_is_creature: true, dead: false, flags: 0, ability: MELEE_SHIELD, at: At::Near, answer: Ok(()) },
        Row { case: "Range 0 at a far placeable: no reach asked", owner_is_creature: true, dead: false, flags: 0, ability: MELEE_SHIELD, at: At::FarLever, answer: Ok(()) },
        Row { case: "Range 0 at itself", owner_is_creature: true, dead: false, flags: 0, ability: MELEE_SHIELD, at: At::Itself, answer: Ok(()) },
        Row { case: "Range 0 at the ground", owner_is_creature: true, dead: false, flags: 0, ability: MELEE_SHIELD, at: At::Ground, answer: Ok(()) },
        Row { case: "Range 1 at a far creature", owner_is_creature: true, dead: false, flags: 0, ability: USE_SPELL, at: At::Far, answer: Ok(()) },
    ];
    let rows_used = use_rows();
    for row in rows {
        let (mut w, area) = world();
        let c = living(&mut w, area);
        if row.dead {
            crate::test_support::set_health(&mut w, c, 0.0);
        }
        flagged(&mut w, c, row.flags, false);
        let owner = if row.owner_is_creature {
            c
        } else {
            placeable(&mut w, area)
        };
        let target = match row.at {
            At::Itself => c,
            At::Ground => OBJECT_INVALID,
            At::Near | At::Far => {
                let t = living(&mut w, area);
                let x = if matches!(row.at, At::Near) { 1.0 } else { 50.0 };
                placed_at(&mut w, t, Vec3::new(x, 0.0, 0.0));
                t
            }
            At::FarLever => w.add(ObjectType::Placeable, "l", "l", area, Vec3::new(50.0, 0.0, 0.0)),
        };
        let answer = rule_with(&mut w, &rows_used, |f| {
            cast_start(&mut f.game, owner, row.ability, target, OBJECT_INVALID)
        });
        assert_eq!(answer, row.answer, "{}", row.case);
    }
}

/// When a use's impact comes from the record, the use-ability command shall immediately run it inside the use for an
/// active member's item ability, releasing its item, else queue it. [UseAbility 0x007A7440: 0x007A7790, 0x007A779B,
/// 0x007A77B6, 0x007A77E5, 0x007A77F1, 0x007A781A]
#[test]
fn a_party_members_item_impact_runs_inside_the_use_and_others_are_queued() {
    struct Row {
        case: &'static str,
        member: bool,
        ability: i32,
        ran_inside: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "an active member's item ability: run, let go", member: true, ability: ITEM_ABILITY, ran_inside: true },
        Row { case: "an active member's spell: queued", member: true, ability: USE_SPELL, ran_inside: false },
        Row { case: "an item ability outside the party: queued, held", member: false, ability: ITEM_ABILITY, ran_inside: false },
    ];
    let rows_used = use_rows();
    for row in rows {
        let (mut w, area) = world();
        let c = living(&mut w, area);
        crate::test_support::declare_recorded(&mut w, c);
        if row.member {
            set_follower_state(&mut w, c, 1);
        }
        let potion = owned_item(&mut w, c, 1, ITEM_ABILITY, "gen_im_potion", None);
        reserved_for(&mut w, potion, &[c]);
        let item = if row.ability == ITEM_ABILITY {
            potion
        } else {
            OBJECT_INVALID
        };
        let record = CastRecord {
            ability: row.ability,
            target: c,
            item,
            ..CastRecord::RESET
        };
        with_cast_record(&mut w, c, record);
        let mut scripts = ability_core_keeping_object_0();
        rule_in(&mut w, &rows_used, Some(&mut scripts), |f| cast_impact(&mut f.game, c));
        let queued = impacts_queued(&mut w);
        assert_eq!(queued.is_empty(), row.ran_inside, "{}", row.case);
        assert_eq!(
            local_object(&w, c, "o0").is_some_and(|o| o != OBJECT_INVALID),
            row.ran_inside,
            "{}: ability_core ran",
            row.case
        );
        let held = if row.ran_inside { vec![] } else { vec![c] };
        assert_eq!(reservations(&w, potion), held, "{}", row.case);
    }
}

/// When a use's impact is queued, the use-ability command shall immediately give it the item as object 1 only for an
/// item ability, a spell's left invalid whatever the record holds. [UseAbility 0x007A7440: 0x007A757B]
#[test]
fn an_impacts_object_1_is_the_item_only_for_an_item_ability() {
    struct Row {
        case: &'static str,
        ability: i32,
        object_1_is_item: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "an item ability: its item", ability: ITEM_ABILITY, object_1_is_item: true },
        Row { case: "a spell with an item in the record: none", ability: USE_SPELL, object_1_is_item: false },
    ];
    let rows_used = use_rows();
    for row in rows {
        let (mut w, area) = world();
        let c = living(&mut w, area);
        let potion = owned_item(&mut w, c, 1, ITEM_ABILITY, "gen_im_potion", None);
        let record = CastRecord {
            ability: row.ability,
            target: c,
            item: potion,
            ..CastRecord::RESET
        };
        with_cast_record(&mut w, c, record);
        let mut scripts = ability_core_keeping_object_0();
        rule_in(&mut w, &rows_used, Some(&mut scripts), |f| cast_impact(&mut f.game, c));
        let queued = impacts_queued(&mut w);
        let [(_, e)] = queued.as_slice() else {
            panic!("{}: one impact queued: {queued:?}", row.case);
        };
        let wanted = if row.object_1_is_item { potion } else { OBJECT_INVALID };
        assert_eq!(
            e.data.get(crate::scripting::event_types::ability_cast_impact::ITEM),
            wanted,
            "{}",
            row.case
        );
    }
}

/// When a use ends without success, the use-ability command shall immediately remove the conjure visual of that ability
/// whose engine int 2, not script int 0, is its ConjureVFX (0: none). [UseAbilityEnd 0x00746BA0: 0x00746C29,
/// 0x00746C84; AbilityIs 0x006517F0; EffectMatcher::VfxIs 0x00742D10: 0x00742D19, 0x00742D20]
#[test]
fn a_failed_use_removes_its_conjure_visual_by_ability_and_row() {
    /// One visual: its ability, its engine int 2, its script int 0.
    type Visual = (i32, i32, i32);
    struct Row {
        case: &'static str,
        ended: i32,
        visuals: &'static [Visual],
        listed: &'static [bool],
    }

    const WITH: i32 = 7;
    const WITHOUT: i32 = 8;
    const ROW: i32 = 12;
    const OTHER_ROW: i32 = 13;
    let tables = TableRows::default()
        .int(abi_base::ID, "AbilityType", crate::test_support::ANY, 1)
        .int(abi_base::ID, "TargetType", crate::test_support::ANY, 1)
        .int(abi_base::ID, "Range", crate::test_support::ANY, 0)
        .int(abi_base::ID, "ConjureVFX", WITH, ROW)
        .int(abi_base::ID, "ConjureVFX", crate::test_support::ANY, 0);
    #[rustfmt::skip]
    let rows = [
        Row { case: "no ConjureVFX: nothing", ended: WITHOUT, visuals: &[(WITH, ROW, 0), (WITH, OTHER_ROW, 0), (WITHOUT, ROW, 0)], listed: &[true, true, true] },
        Row { case: "its ability and row alone", ended: WITH, visuals: &[(WITH, ROW, 0), (WITH, OTHER_ROW, 0), (WITHOUT, ROW, 0)], listed: &[false, true, true] },
        Row { case: "the script int 0 is not compared", ended: WITH, visuals: &[(WITH, OTHER_ROW, ROW)], listed: &[true] },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = living(&mut w, area);
        let ids: Vec<i32> = row
            .visuals
            .iter()
            .map(|&(ability, engine_row, script_int0)| {
                let id = rule_with(&mut w, &tables, |f| {
                    add_conjure_effect(&mut f.game, c, engine_row, ability, 1500)
                });
                with_effect_ints(&mut w, c, id, engine_row, script_int0);
                id
            })
            .collect();
        rule_with(&mut w, &tables, |f| remove_conjure_visual(&mut f.game, c, row.ended));
        let listed: Vec<bool> = ids
            .iter()
            .map(|&id| w.effects(c).unwrap().iter().any(|e| e.id == id && !e.invalid))
            .collect();
        assert_eq!(listed, row.listed, "{}", row.case);
    }
}

/// CSSubActionHandler::UseAbility (0x007A7440) returns -1 if GetInt(CastAnim) fails, before the flags check.
#[test]
fn proof_ability_missing_cast_anim() {
    let (mut w, area) = world();
    let c = living(&mut w, area);
    // The spell's row without its CastAnim cell; then with an explicit 0, a use with no cast clip.
    let rows = TableRows::default()
        .int(abi_base::ID, "AbilityType", USE_SPELL, 2)
        .int(abi_base::ID, "TargetType", USE_SPELL, 0x24)
        .int(abi_base::ID, "Range", USE_SPELL, 1);
    let result = rule_with(&mut w, &rows, |f| {
        cast_start(&mut f.game, c, USE_SPELL, c, OBJECT_INVALID)
    });
    assert_eq!(result, Err(FAILED));
    let rows = rows.int(abi_base::ID, "CastAnim", USE_SPELL, 0);
    let result = rule_with(&mut w, &rows, |f| {
        cast_start(&mut f.game, c, USE_SPELL, c, OBJECT_INVALID)
    });
    assert_eq!(result, Ok(()));
}

/// CSCommandHandler::UseAbilityEnd (0x00746BA0) removes matching effects before EndShared (0x00746900).
#[test]
fn proof_ability_failed_cast_cleans_up_synchronously() {
    let (mut w, area) = world();
    let c = living(&mut w, area);
    let rows = use_rows();
    let id = rule_with(&mut w, &rows, |f| {
        add_conjure_effect(&mut f.game, c, 12, USE_SPELL, 1500)
    });
    with_effect_ints(&mut w, c, id, 12, 12);
    let cmd = CommandData {
        kind: USE_ABILITY,
        ints: vec![USE_SPELL],
        ..CommandData::default()
    };
    w.command_ended(&rows, c, &cmd, FAILED, true);
    let still_valid = w.effects(c).unwrap().iter().any(|e| e.id == id && !e.invalid);
    assert!(!still_valid, "failed use still has its conjure visual");
}

/// When a creature's UseAbility ends with any result but 1, its end shall take the ability's conjure visual off at once;
/// a success and another command's end keep it. [UseAbilityEnd 0x00746BA0: the result against 1 at 0x00746BE6,
/// 0x00746C29]
#[test]
fn a_use_that_did_not_succeed_takes_its_conjure_off_at_its_end() {
    use crate::game::commands::{CLEARED, SUCCESSFUL, WAIT};
    // (case, the command's type, the result, whether the conjure goes)
    #[rustfmt::skip]
    let cases = [
        ("a use failing", USE_ABILITY, FAILED, true),
        ("a use cleared", USE_ABILITY, CLEARED, true),
        ("a use succeeding", USE_ABILITY, SUCCESSFUL, false),
        ("another type failing", WAIT, FAILED, false),
    ];
    for (case, kind, status, goes) in cases {
        let (mut w, area) = world();
        let c = living(&mut w, area);
        let rows = use_rows();
        let id = rule_with(&mut w, &rows, |f| {
            add_conjure_effect(&mut f.game, c, 12, USE_SPELL, 1500)
        });
        with_effect_ints(&mut w, c, id, 12, 12);
        let cmd = CommandData {
            kind,
            ints: vec![USE_SPELL],
            ..CommandData::default()
        };
        w.command_ended(&rows, c, &cmd, status, status != CLEARED);
        let kept = w.effects(c).unwrap().iter().any(|e| e.id == id && !e.invalid);
        assert_eq!(kept, !goes, "{case}");
    }
}

#[test]
fn only_clip_done_can_start_the_conjure_loop() {
    use crate::animation::clip_end::{EndedClip, clip_done};
    use crate::animation::clip_set::Sampling;
    use crate::animation::playing::PlayingRows;

    let mut world = World::default();
    let (caster, _, mut state) = casting(&mut world, CastPhase::Approach);
    let entity = world.entity_of(caster).unwrap();
    world.ecs_mut().entity_mut(entity).insert(PlayingRows::default());
    state.row.conjure_anim = 244;
    state.conjure = 2.0;
    let rows = TableRows::default().int(crate::tables::anim_base::ID, "TransitionTo", 244, 264);
    let mut host = Recorded {
        clips: [(244, 0.5), (264, 1.0)].into_iter().collect(),
        ..Recorded::default()
    };
    rule_with(&mut world, &rows, |f| {
        let game = &mut f.game;
        let mut length = 0;
        assert_eq!(
            state.conjure_run(game.world, game.tables, &mut host, caster, 0, &mut length),
            Answer::GoingOn
        );
        assert_eq!(game.world.playing(caster), Some(244));
        let clip = EndedClip {
            row: 244,
            looping: false,
            sampling: Sampling::Normal,
        };
        clip_done(game, caster, clip, 244);
        assert_eq!(game.world.playing(caster), Some(264));

        // Another animation takes over before the caster's next command step.
        crate::animation::play::played(game.world, game.tables, caster, 108, 1.0, 3.0, false);
        host.now = 0.6;
        assert_eq!(
            state.conjure_run(game.world, game.tables, &mut host, caster, 600, &mut length),
            Answer::GoingOn
        );
        assert!(host.played.is_empty(), "command replayed {:?}", host.played);
        assert_eq!(game.world.playing(caster), Some(108));
    });
}
