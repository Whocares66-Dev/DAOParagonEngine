//! Sync partners, matching halves, and refused applies.

use super::sync_fixtures::*;
use super::*;
use crate::game::effects::life::EVENT_REMOVE;
use crate::game::effects::sync_pair::is_sync;
use crate::game::sync::{TYPE_OVERWHELMED, TYPE_OVERWHELMING};

/// ApplyEffectOnObject(duration type, SetEffectObject(Effect(kind), 1, victim), target, duration, OBJECT_SELF,
/// ability).
fn apply_sync(world: &mut World, caller: u32, target: u32, kind: i32, victim: u32, duration_type: i32) -> Vec<String> {
    let ops = vec![
        Op::Const(Value::Int(90133)),
        Op::Const(Value::Object(caller)),
        Op::Const(Value::Float(10.0)),
        Op::Const(Value::Object(target)),
        Op::Const(Value::Object(victim)),
        Op::Const(Value::Int(1)),
        Op::Const(Value::Int(kind)),
        Op::Action {
            command: EFFECT,
            args: 1,
        },
        Op::Action {
            command: crate::scripting::commands::names::SET_EFFECT_OBJECT,
            args: 3,
        },
        Op::Const(Value::Int(duration_type)),
        Op::Action {
            command: ENGINE_APPLY_EFFECT_ON_OBJECT,
            args: 6,
        },
        Op::Retn,
    ];
    run(world, Some(&SYNC_ROWS), caller, ops).1
}

/// The ids of the pair's tests: the attacker's half, the victim's half, the effect the victim shows.
const ATTACKERS: i32 = 10;

/// Runs a step with the pair's tables and the scripts: the effect events the creatures' scripts were told, applies
/// first.
fn events_told(w: &mut World, step: impl FnOnce(&mut Functions<'_>)) -> Vec<i32> {
    let ((), log) = rule(w, Some(&PAIR_ROWS), step);
    [EVENT_APPLY, EVENT_REMOVE]
        .into_iter()
        .flat_map(|event| {
            log.iter()
                .filter(move |line| **line == event.to_string())
                .map(move |_| event)
        })
        .collect()
}

/// When the effects manager asks whether an effect is sync, the sync pairs shall answer yes for a death whose script
/// int 0 is above 0, or a ranked animated effect whose ability's sync row has a Percentage above 0.
/// [CGameEffect::IsSync 0x00A653D0]
#[test]
fn which_effects_are_sync() {
    struct Case {
        case: &'static str,
        e: EffectData,
        sync: bool,
    }

    let no_animation = EffectData {
        animation: 0,
        ..half(1, TYPE_GRABBING, 1, GRAB, 2)
    };
    let no_rank = EffectData {
        priority: 0,
        ..half(1, TYPE_GRABBING, 1, GRAB, 2)
    };
    #[rustfmt::skip]
    let cases: [Case; 8] = [
        Case { case: "a grab's half, whose ability has a sync row", e: half(1, TYPE_GRABBING, 1, GRAB, 2), sync: true },
        Case { case: "a knockdown made by no ability", e: half(1, KNOCKDOWN, 1, 0, 2), sync: false },
        Case { case: "a knockdown made by the grab's ability", e: half(1, KNOCKDOWN, 1, GRAB, 2), sync: true },
        Case { case: "a half of an ability with no sync row", e: half(1, TYPE_GRABBING, 1, NOT_SYNC, 2), sync: false },
        Case { case: "an effect with no animation", e: no_animation, sync: false },
        Case { case: "an effect whose animation does not rank", e: no_rank, sync: false },
        Case { case: "a death whose script integer 0 is above 0", e: sync_death(1, 1, DURATION_PERMANENT), sync: true },
        Case { case: "a death whose script integer 0 is 0", e: sync_death(1, 0, DURATION_PERMANENT), sync: false },
    ];
    for Case { case, e, sync } in cases {
        assert_eq!(is_sync(&PAIR_ROWS, &e), sync, "{case}");
    }
}

/// When the effects manager asks a sync effect's partner, the sync pairs shall answer the creature its object 1 names
/// for the holder's own half, and its creator for the other. [CGameEffect::SyncPartner 0x0079F510, IsHolderCreator
/// 0x0079F4F0]
#[test]
fn a_sync_effects_partner_is_the_named_creature_or_the_creator() {
    struct Case {
        case: &'static str,
        holder: u32,
        e: EffectData,
        other: u32,
    }

    let (attacker, victim) = (1, 2);
    let names_none = EffectData {
        script: DataArrays::default(),
        ..half(1, TYPE_GRABBING, attacker, GRAB, victim)
    };
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "the attacker's own half: its victim", holder: attacker, e: half(1, TYPE_GRABBING, attacker, GRAB, victim), other: victim },
        Case { case: "the victim's half: its maker", holder: victim, e: half(1, TYPE_GRABBED, attacker, GRAB, victim), other: attacker },
        Case { case: "the attacker's half naming none", holder: attacker, e: names_none, other: OBJECT_INVALID },
    ];
    for Case { case, holder, e, other } in cases {
        assert_eq!(partner(holder, &e), other, "{case}");
    }
}

/// What the attacker and the victim hold before a half is handed over.
#[derive(Clone, Copy)]
enum Held {
    /// The attacker holds its half of the grab; the victim nothing.
    AttackerHalf,
    /// The same, and the victim holds an effect whose animation ranks at the priority given.
    VictimShows(i32),
    /// The attacker's half is an equipped effect.
    AttackerHalfEquipped,
    /// The attacker holds a grab's half made by another creature through the ability, and one it made through another.
    AttackerHoldsOthers,
    /// The victim holds its half; the attacker nothing.
    VictimHalf,
}

/// One case of a half handed over: what is held, the metres apart, whether the victim's half is handed (else the
/// attacker's), whether it stands, whether the other's half holds after, and the events the scripts are told.
struct Handover {
    case: &'static str,
    held: Held,
    apart: f32,
    to_victim: bool,
    stands: bool,
    other_holds: bool,
    told: &'static [i32],
}

/// Fixture: two creatures within the grab's reach, and a little more than a metre past it.
const NEAR: f32 = 2.0;

const FAR: f32 = GRAB_REACH + 1.07;

#[rustfmt::skip]
const HANDOVERS: [Handover; 11] = [
    Handover { case: "within reach, outranked by nothing", held: Held::AttackerHalf, apart: NEAR, to_victim: true, stands: true, other_holds: true, told: &[EVENT_APPLY] },
    Handover { case: "a victim knocked down (981) is grabbed", held: Held::VictimShows(981), apart: NEAR, to_victim: true, stands: true, other_holds: true, told: &[EVENT_APPLY] },
    Handover { case: "a victim showing an effect as high", held: Held::VictimShows(989), apart: NEAR, to_victim: true, stands: false, other_holds: false, told: &[EVENT_REMOVE] },
    Handover { case: "a victim showing an effect higher", held: Held::VictimShows(995), apart: NEAR, to_victim: true, stands: false, other_holds: false, told: &[EVENT_REMOVE] },
    Handover { case: "past the distance and a metre", held: Held::AttackerHalf, apart: FAR, to_victim: true, stands: false, other_holds: false, told: &[EVENT_REMOVE] },
    Handover { case: "within the distance and a metre", held: Held::AttackerHalf, apart: GRAB_REACH + 0.93, to_victim: true, stands: true, other_holds: true, told: &[EVENT_APPLY] },
    Handover { case: "outranked and too far: the rank first", held: Held::VictimShows(989), apart: FAR, to_victim: true, stands: false, other_holds: false, told: &[EVENT_REMOVE] },
    Handover { case: "the attacker's own half too far", held: Held::VictimHalf, apart: FAR, to_victim: false, stands: false, other_holds: false, told: &[EVENT_REMOVE] },
    Handover { case: "the attacker's own half within reach", held: Held::VictimHalf, apart: NEAR, to_victim: false, stands: true, other_holds: true, told: &[EVENT_APPLY] },
    Handover { case: "an equipped other half is spared", held: Held::AttackerHalfEquipped, apart: FAR, to_victim: true, stands: false, other_holds: true, told: &[] },
    Handover { case: "only the ability's effects by its creator go", held: Held::AttackerHoldsOthers, apart: FAR, to_victim: true, stands: false, other_holds: true, told: &[] },
];

/// What a hand-over left: whether the half stands and is listed, whether the other's half holds, whether the attacker's
/// half of the other ability holds, and the events told.
struct HandedOver {
    stands: bool,
    listed: bool,
    other_holds: bool,
    other_ability_holds: bool,
    told: Vec<i32>,
}

/// An ogre and its victim `apart` metres apart holding what `held` says, and one half handed to its holder as the
/// effects manager adds it.
fn hand_over(held: Held, apart: f32, to_victim: bool) -> HandedOver {
    let mut w = World::default();
    let ogre = pair_creature(&mut w, Vec3::ZERO);
    let victim = pair_creature(&mut w, Vec3::new(0.0, apart, 0.0));
    let third = pair_creature(&mut w, Vec3::ZERO);
    let attackers_half = half(ATTACKERS, TYPE_GRABBING, ogre, GRAB, victim);
    let victims_half = half(VICTIMS, TYPE_GRABBED, ogre, GRAB, victim);
    let (ogre_holds, victim_holds) = match held {
        Held::AttackerHalf => (vec![attackers_half.clone()], vec![]),
        Held::VictimShows(priority) => (
            vec![attackers_half.clone()],
            vec![EffectData {
                priority,
                ..half(SHOWN_ID, KNOCKDOWN, third, 0, OBJECT_INVALID)
            }],
        ),
        Held::AttackerHalfEquipped => (
            vec![EffectData {
                duration_type: DURATION_EQUIPPED,
                ..attackers_half.clone()
            }],
            vec![],
        ),
        Held::AttackerHoldsOthers => (
            vec![
                EffectData {
                    creator: third,
                    ..attackers_half.clone()
                },
                EffectData {
                    id: ATTACKERS + 1,
                    ability: OVERWHELM,
                    ..attackers_half.clone()
                },
            ],
            vec![],
        ),
        Held::VictimHalf => (vec![], vec![victims_half.clone()]),
    };
    *w.effects_mut(ogre).unwrap() = ogre_holds.into();
    *w.effects_mut(victim).unwrap() = victim_holds.into();
    let (holder, handed, other, others) = if to_victim {
        (victim, victims_half, ogre, ATTACKERS)
    } else {
        (ogre, attackers_half, victim, VICTIMS)
    };
    let id = handed.id;
    let told = events_told(&mut w, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, holder, handed);
    });
    HandedOver {
        stands: holds(&w, holder, id),
        listed: list_of(&w, holder).with_invalid().iter().any(|e| e.id == id),
        other_holds: holds(&w, other, others),
        other_ability_holds: holds(&w, ogre, ATTACKERS + 1),
        told,
    }
}

/// A spider holding its overwhelming as its top and its prey the overwhelmed, the prey's effects applied again with the
/// holder told: the world, the spider, the prey and what the scripts printed.
fn applied_again_outranking_itself() -> (World, u32, u32, Vec<String>) {
    let mut w = World::default();
    let spider = drawn(&mut w, "keeper");
    let prey = drawn(&mut w, "keeper");
    w.effects_mut(spider).unwrap().push(EffectData {
        priority: 10,
        animation: 2019,
        ..held(TYPE_OVERWHELMING, DURATION_PERMANENT, OVERWHELM, spider, 2)
    });
    w.effects_mut(prey).unwrap().push(EffectData {
        priority: 10,
        animation: 2055,
        ..held(TYPE_OVERWHELMED, DURATION_PERMANENT, OVERWHELM, spider, 1)
    });
    let log = rule(&mut w, Some(&SYNC_ROWS), |f| {
        crate::game::effects::suspend::apply_all_effects(&mut f.game, prey, Notify::Told);
    })
    .1;
    (w, spider, prey, log)
}

/// If a sync half is applied under a top that ranks as high, or past its ability's Distance and 1 m from its partner,
/// then the effects manager shall immediately list it invalid, telling no script. [ApplyEffect 0x007A0E30: the `JL` at
/// 0x007A0F67, the slack 0x00ADE218 added at 0x007A1083, 0x007A1089]
#[test]
fn a_sync_half_outranked_or_too_far_is_refused() {
    for Handover {
        case,
        held,
        apart,
        to_victim,
        stands,
        ..
    } in HANDOVERS
    {
        let after = hand_over(held, apart, to_victim);
        assert_eq!(after.stands, stands, "{case}");
        assert!(after.listed, "{case}: listed either way");
    }
    // Never too far: an ability with no Distance, a partner that is no object, an ability with no sync row, an engine
    // type (0x007A0EFB, 0x007A101A, 0x007A1053, 0x007A105B); and without the tables nothing is sync.
    let mut w = World::default();
    let ogre = pair_creature(&mut w, Vec3::ZERO);
    let victim = pair_creature(&mut w, Vec3::new(0.0, 9.0, 0.0));
    let engine_type = EffectData {
        kind: TYPE_PARALYZE,
        ..half(4, TYPE_GRABBED, ogre, GRAB, victim)
    };
    let never = [
        (
            "an ability with no Distance",
            half(1, TYPE_GRABBED, ogre, NO_DISTANCE, victim),
        ),
        ("a partner that is no object", half(2, TYPE_GRABBED, GONE, GRAB, victim)),
        (
            "an ability with no sync row",
            half(3, TYPE_GRABBED, ogre, NOT_SYNC, victim),
        ),
        ("an engine type", engine_type),
    ];
    for (case, handed) in never {
        let id = handed.id;
        *w.effects_mut(victim).unwrap() = Vec::new().into();
        events_told(&mut w, |f| {
            crate::game::effects::life::hold_effect(&mut f.game, victim, handed);
        });
        assert!(holds(&w, victim, id), "never too far: {case}");
    }
    *w.effects_mut(victim).unwrap() = Vec::new().into();
    hand(&mut w, None, victim, half(5, TYPE_GRABBED, ogre, GRAB, victim));
    assert!(holds(&w, victim, 5), "never too far: no tables");
    // Through a script: the overwhelmed on a prey knocked down, within reach, then too far (3.2 m against 2.1 + 1.0).
    let mut w = World::default();
    let spider = drawn(&mut w, "keeper");
    let prey = drawn(&mut w, "keeper");
    w.place_mut(prey).unwrap().position = Vec3::new(0.0, 2.0, 0.0);
    apply_sync(&mut w, spider, spider, TYPE_OVERWHELMING, prey, DURATION_TEMPORARY);
    apply_by(
        &mut w,
        Some(&SYNC_ROWS),
        spider,
        prey,
        KNOCKDOWN,
        DURATION_TEMPORARY,
        5.0,
    );
    apply_sync(&mut w, spider, prey, TYPE_OVERWHELMED, prey, DURATION_PERMANENT);
    assert!(
        effect_on(&w, prey).iter().all(|e| e.kind != TYPE_OVERWHELMED),
        "outranked by the knockdown"
    );
    w.effects_mut(prey).unwrap().clear();
    apply_sync(&mut w, spider, spider, TYPE_OVERWHELMING, prey, DURATION_TEMPORARY);
    apply_sync(&mut w, spider, prey, TYPE_OVERWHELMED, prey, DURATION_PERMANENT);
    assert!(
        effect_on(&w, prey).iter().any(|e| e.kind == TYPE_OVERWHELMED),
        "within reach: it stands"
    );
    w.effects_mut(prey).unwrap().clear();
    w.place_mut(prey).unwrap().position = Vec3::new(0.0, 3.2, 0.0);
    apply_sync(&mut w, spider, prey, TYPE_OVERWHELMED, prey, DURATION_PERMANENT);
    assert!(effect_on(&w, prey).is_empty(), "too far");
    // A listed top applied again is compared with itself: refused, no APPLY_EFFECT.
    let (w, _, prey, log) = applied_again_outranking_itself();
    assert!(log.iter().all(|l| l != &EVENT_APPLY.to_string()), "{log:?}");
    assert!(list_of(&w, prey)[0].invalid, "a listed top applied again");
}

/// When the effects manager refuses a sync half, the sync pairs shall immediately end the valid other half of its
/// ability and creator: on the creator when outranked, on the partner when too far. [ApplyEffect 0x007A0E30: 0x007A0F7C
/// and 0x007A0FCC, 0x007A104A and 0x007A10E4; RemoveMatchingEffects 0x007A0C90 with AbilityIs and CreatorIs]
#[test]
fn a_refused_sync_half_ends_the_other_half() {
    for Handover {
        case,
        held,
        apart,
        to_victim,
        other_holds,
        told,
        ..
    } in HANDOVERS
    {
        let after = hand_over(held, apart, to_victim);
        assert_eq!(after.other_holds, other_holds, "{case}: the other's half");
        assert_eq!(after.told, told, "{case}: the scripts");
        if matches!(held, Held::AttackerHoldsOthers) {
            assert!(after.other_ability_holds, "{case}: the other ability's");
        }
    }
    // Through a script: the spider's overwhelming applied too far from its prey ends the prey's overwhelmed.
    let (mut w, area) = world();
    let spider = creature(&mut w, area, 0, Vec3::ZERO);
    let prey = creature(&mut w, area, 0, Vec3::new(0.0, 2.0, 0.0));
    apply_sync(&mut w, spider, prey, TYPE_OVERWHELMED, prey, DURATION_PERMANENT);
    assert_eq!(
        listed(&w, prey),
        [(TYPE_OVERWHELMED, false)],
        "within Distance and a metre"
    );
    w.place_mut(prey).unwrap().position = Vec3::new(0.0, 3.2, 0.0);
    apply_sync(&mut w, spider, spider, TYPE_OVERWHELMING, prey, DURATION_TEMPORARY);
    assert_eq!(listed(&w, spider), [(TYPE_OVERWHELMING, true)], "refused");
    assert_eq!(listed(&w, prey), [(TYPE_OVERWHELMED, true)], "the partner's half ended");
    // The spider's own half goes when the prey's is refused for being outranked.
    let mut w = World::default();
    let spider = drawn(&mut w, "keeper");
    let prey = drawn(&mut w, "keeper");
    w.place_mut(prey).unwrap().position = Vec3::new(0.0, 2.0, 0.0);
    apply_sync(&mut w, spider, spider, TYPE_OVERWHELMING, prey, DURATION_TEMPORARY);
    apply_by(
        &mut w,
        Some(&SYNC_ROWS),
        spider,
        prey,
        KNOCKDOWN,
        DURATION_TEMPORARY,
        5.0,
    );
    apply_sync(&mut w, spider, prey, TYPE_OVERWHELMED, prey, DURATION_PERMANENT);
    assert!(effect_on(&w, spider).is_empty(), "outranked: the maker's half ended");
    let (w, spider, _, _) = applied_again_outranking_itself();
    assert!(
        effect_on(&w, spider).iter().all(|e| e.kind != TYPE_OVERWHELMING),
        "a listed top applied again"
    );
}
