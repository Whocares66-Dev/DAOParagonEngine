//! How a sync half releases its holder or hands off to its command.

use super::sync_fixtures::*;
use super::*;
use crate::ai::movement::set_controller_interaction_count;
use crate::animation::sync_align;
use crate::game::effects::sync_pair::{Released, taken_over_by_its_command};

/// Who made the effect that is released.
#[derive(Clone, Copy)]
enum Lender {
    /// A creature whose appearance row is the one given.
    Creature(i32),
    Placeable,
    /// No object of the world any more.
    Gone,
}

/// The host's part of a release: the tree to take off, and whether the pause is played.
type HostPart = Option<(Option<&'static str>, bool)>;

/// One case of a release: who made it, the marks before (clip, tree, controller), the host's part, the marks after,
/// the controller back, the pair let go.
struct ReleaseCase {
    case: &'static str,
    lender: Lender,
    marks: [i32; 3],
    host: HostPart,
    marks_after: [i32; 3],
    controller_back: bool,
    let_go: bool,
}

/// When a sync half is removed from a creature, the sync pairs shall immediately give back what is still marked taken,
/// in this order: the lent tree, the controller, the clip by the pause. [CCCreature::SEffectsHolder_OnSyncEffectRemoved
/// 0x006B9330: 0x006B9382 to 0x006B93CA, 0x006B9400, 0x006B940F, 0x006B944C]
#[test]
fn a_removed_sync_half_gives_back_what_it_took_in_order() {
    let tree = Some("sync_tree");
    #[rustfmt::skip]
    let cases = [
        ReleaseCase { case: "nothing marked", lender: Lender::Creature(TREE_APPEARANCE), marks: [0, 0, 0], host: None, marks_after: [0, 0, 0], controller_back: false, let_go: false },
        ReleaseCase { case: "the tree, by its name", lender: Lender::Creature(TREE_APPEARANCE), marks: [0, 1, 0], host: Some((tree, false)), marks_after: [0, 0, 0], controller_back: false, let_go: false },
        ReleaseCase { case: "a lender naming none now", lender: Lender::Creature(EMPTY_TREE_APPEARANCE), marks: [0, 1, 0], host: None, marks_after: [0, 0, 0], controller_back: false, let_go: false },
        ReleaseCase { case: "a lender that is no creature", lender: Lender::Placeable, marks: [0, 1, 0], host: None, marks_after: [0, 0, 0], controller_back: false, let_go: false },
        ReleaseCase { case: "a lender that is gone", lender: Lender::Gone, marks: [0, 1, 0], host: None, marks_after: [0, 0, 0], controller_back: false, let_go: false },
        ReleaseCase { case: "the controller, nothing for the host", lender: Lender::Gone, marks: [0, 0, 1], host: None, marks_after: [0, 0, 0], controller_back: true, let_go: false },
        ReleaseCase { case: "the clip: the pause, which lets go", lender: Lender::Gone, marks: [1, 0, 0], host: Some((None, true)), marks_after: [0, 0, 0], controller_back: false, let_go: true },
        ReleaseCase { case: "all three, one entry", lender: Lender::Creature(TREE_APPEARANCE), marks: [1, 1, 1], host: Some((tree, true)), marks_after: [0, 0, 0], controller_back: true, let_go: true },
        ReleaseCase { case: "a mark not 1 is no taking", lender: Lender::Creature(TREE_APPEARANCE), marks: [2, 2, 2], host: None, marks_after: [2, 2, 2], controller_back: false, let_go: false },
    ];
    for ReleaseCase {
        case,
        lender,
        marks,
        host,
        marks_after,
        controller_back,
        let_go,
    } in cases
    {
        let mut w = World::default();
        let holder = pair_creature(&mut w, Vec3::ZERO);
        let partner = pair_creature(&mut w, Vec3::ZERO);
        set_controller_interaction_count(&mut w, holder, 0);
        w.place_mut(holder).unwrap().placement.manual = true;
        let record = w.sync_align_mut(holder).unwrap().record_mut();
        record.creature = Some(partner);
        record.a = Some(1);
        record.b = Some(2);
        sync_align::set_rate(&mut w, holder, 0.5);
        let creator = match lender {
            Lender::Creature(appearance) => {
                w.model_state_mut(partner).unwrap().appearance = appearance;
                partner
            }
            Lender::Placeable => {
                let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
                w.model_state_mut(door).unwrap().appearance = TREE_APPEARANCE;
                door
            }
            Lender::Gone => GONE,
        };
        let mut e = EffectData {
            engine: DataArrays::from(Lists {
                flags: marks.to_vec(),
                ..Lists::default()
            }),
            ..half(VICTIMS, TYPE_GRABBED, creator, GRAB, holder)
        };
        crate::game::effects::sync_pair::release(&mut w, Some(&PAIR_ROWS), holder, &mut e);
        let expected: Vec<Released> = host
            .into_iter()
            .map(|(tree, pause)| Released {
                holder,
                tree: tree.map(str::to_owned),
                pause,
            })
            .collect();
        assert_eq!(w.told::<Released>(), expected, "{case}: the host's part");
        assert_eq!(e.engine.flags(), marks_after, "{case}: the marks");
        assert_eq!(
            controller_counts(&w, holder),
            i32::from(controller_back),
            "{case}: the controller"
        );
        assert_eq!(
            placed_by_root_motion(&w, holder),
            !controller_back,
            "{case}: the placement"
        );
        assert_eq!(w.sync_rate_runs(holder), !let_go, "{case}: the pair");
    }
    // A holder that is no creature: its slot 0x74 does nothing.
    let mut w = World::default();
    let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
    let mut e = EffectData {
        engine: DataArrays::from(Lists {
            flags: vec![1, 0, 1],
            ..Lists::default()
        }),
        ..half(1, TYPE_GRABBED, door, GRAB, door)
    };
    crate::game::effects::sync_pair::release(&mut w, Some(&PAIR_ROWS), door, &mut e);
    assert_eq!(e.engine.flags(), [1, 0, 1], "a placeable keeps its marks");
    assert!(w.told::<Released>().is_empty(), "a placeable");
}

/// A creature out of the others' way holding one effect of the type, its clip and controller marked taken.
fn holder_of_a_started_effect(w: &mut World, kind: i32) -> u32 {
    let holder = pair_creature(w, Vec3::ZERO);
    set_controller_interaction_count(w, holder, 0);
    w.place_mut(holder).unwrap().placement.manual = true;
    let e = EffectData {
        engine: DataArrays::from(Lists {
            flags: vec![1, 0, 1],
            ..Lists::default()
        }),
        ..half(VICTIMS, kind, holder, 0, holder)
    };
    w.effects_mut(holder).unwrap().push(e);
    holder
}

/// The host's part of a release that plays the pause and takes off no tree, where `given`.
fn pause_released(holder: u32, given: bool) -> Vec<Released> {
    given
        .then_some(Released {
            holder,
            tree: None,
            pause: true,
        })
        .into_iter()
        .collect()
}

/// When an effect of an engine type is removed, the effects manager shall never give back what a start marked taken.
/// [EffectsManager::RemoveEffect 0x007A08E0: the return at 0x007A096A before slot 0x74 at 0x007A0983]
#[test]
fn only_the_removal_of_a_scripted_type_gives_back() {
    struct Case {
        case: &'static str,
        kind: i32,
        given: bool,
        controller: i32,
    }
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "a scripted type gives back", kind: TYPE_GRABBED, given: true, controller: 1 },
        Case { case: "an engine type does not", kind: TYPE_VISUAL_EFFECT, given: false, controller: 0 },
    ];
    for Case {
        case,
        kind,
        given,
        controller,
    } in cases
    {
        let mut w = World::default();
        let holder = holder_of_a_started_effect(&mut w, kind);
        rule(&mut w, None, |f| {
            crate::game::effects::life::end_effect(&mut f.game, holder, VICTIMS, Notify::Quiet)
        });
        assert_eq!(w.told::<Released>(), pause_released(holder, given), "{case}");
        assert_eq!(controller_counts(&w, holder), controller, "{case}");
    }
}

/// After a holder's suspension has given back a listed sync half's marks, the sync pairs shall give nothing back at a
/// second suspension. [RemoveAllEffects 0x007A1710; OnSyncEffectRemoved 0x006B9330 clears each mark it gives back]
#[test]
fn a_suspended_holders_half_is_given_back_once() {
    let mut w = World::default();
    let holder = holder_of_a_started_effect(&mut w, TYPE_GRABBED);
    suspended(&mut w, holder);
    assert_eq!(
        taken(&list_of(&w, holder)[0]),
        (false, false, false),
        "owing nothing, still listed"
    );
    assert_eq!(w.told::<Released>().len(), 1, "the first suspension");
    w.forget_told::<Released>();
    suspended(&mut w, holder);
    assert!(w.told::<Released>().is_empty(), "the second suspension");
}

/// When the execute-effect command comes to a creature's sync half, the sync pairs shall immediately clear the lent
/// tree's mark, and for a clip that plays once also the clip's and the controller's. [CSSubActionHandler::ExecuteEffect
/// 0x007AAC10: 0x007AB169, the jump at 0x007AB19A, 0x007AB252, 0x007AB2C7]
#[test]
fn the_execute_effect_takes_over_what_the_start_took() {
    struct Case {
        case: &'static str,
        looping: bool,
        owed: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "a clip played once: the removal owes nothing", looping: false, owed: false },
        Case { case: "a looping clip: the tree alone; the removal owes the rest", looping: true, owed: true },
    ];
    for Case { case, looping, owed } in cases {
        let mut w = World::default();
        let holder = holder_of_a_started_effect(&mut w, TYPE_GRABBED);
        let ogre = pair_creature(&mut w, Vec3::ZERO);
        w.model_state_mut(ogre).unwrap().appearance = TREE_APPEARANCE;
        let e = &mut w.effects_mut(holder).unwrap().list[0];
        e.creator = ogre;
        e.engine.set_flags(vec![1, 1, 1]);
        taken_over_by_its_command(&mut w, holder, TYPE_GRABBED, looping);
        assert!(!list_of(&w, holder)[0].took(Taken::Tree), "{case}: the tree");
        rule(&mut w, Some(&PAIR_ROWS), |f| {
            crate::game::effects::life::end_effect(&mut f.game, holder, VICTIMS, Notify::Quiet)
        });
        assert_eq!(
            w.told::<Released>(),
            pause_released(holder, owed),
            "{case}: the host's part"
        );
        assert_eq!(controller_counts(&w, holder), i32::from(owed), "{case}: the controller");
    }
}

/// When a holder is deactivated, set down elsewhere or made to jump, the effects holder shall immediately end each sync
/// effect it holds but those of the death, innate and equipped durations. [EffectsHolder::RemoveSyncEffects
/// 0x007A0DC0, called at 0x00698E3A, 0x00655643, 0x007A3F48, 0x007A42AD]
#[test]
fn a_holder_moved_elsewhere_loses_its_sync_effects() {
    struct Case {
        case: &'static str,
        effects: Vec<EffectData>,
        kept: Vec<i32>,
    }

    let grab = |id: i32, ability: i32, duration_type: i32| EffectData {
        duration_type,
        ..half(id, TYPE_GRABBED, 1, ability, 2)
    };
    let cases: [Case; 4] = [
        Case {
            case: "every sync effect goes, temporary or permanent",
            effects: vec![grab(1, GRAB, DURATION_TEMPORARY), grab(2, GRAB, DURATION_PERMANENT)],
            kept: vec![],
        },
        Case {
            case: "an effect that is not sync stays",
            effects: vec![grab(1, NOT_SYNC, DURATION_TEMPORARY), grab(2, GRAB, DURATION_TEMPORARY)],
            kept: vec![1],
        },
        Case {
            case: "the death's, innate and equipped durations are spared",
            effects: vec![
                grab(1, GRAB, DURATION_DEATH),
                grab(2, GRAB, DURATION_INNATE),
                grab(3, GRAB, DURATION_EQUIPPED),
                grab(4, GRAB, DURATION_TEMPORARY),
            ],
            kept: vec![1, 2, 3],
        },
        Case {
            case: "a sync death not of the death's duration goes, one not sync stays",
            effects: vec![
                sync_death(1, 1, DURATION_TEMPORARY),
                sync_death(2, 0, DURATION_TEMPORARY),
            ],
            kept: vec![2],
        },
    ];
    for Case { case, effects, kept } in cases {
        let mut w = World::default();
        let c = pair_creature(&mut w, Vec3::ZERO);
        *w.effects_mut(c).unwrap() = effects.into();
        rule(&mut w, Some(&PAIR_ROWS), |f| {
            crate::game::effects::sync_pair::remove_sync_effects(&mut f.game, c);
        });
        let valid: Vec<i32> = list_of(&w, c).valid().map(|e| e.id).collect();
        assert_eq!(valid, kept, "{case}");
    }
}
