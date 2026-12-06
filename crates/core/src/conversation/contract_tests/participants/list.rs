//! The participant records (`Conversation` +0x70, 0x14 bytes each: the id, bound +4, marked +5, the pose +8 and +0xC, the
//! ambient pattern +0x10) as the cut and the dialogue mode change them, and who the list holds still
//! (`GameModeDialog::IsParticipant` 0x0068CC30 over `Conversation::HasParticipant` 0x007F0930).

use super::*;
use crate::conversation::cutscene::follower_ani_hack::PoseRecord;
use crate::conversation::participants::{admit, erase, let_go};

/// One call a caller makes on the list: the cut (`BindParticipant`, `MarkParticipantForRemoval`, the actor's pattern), the
/// dialogue mode and the conversation (`AddParticipant`, the releases and removals).
#[derive(Clone, Copy, Debug)]
enum Op {
    Add(u32),
    Bind(u32),
    Mark(u32),
    /// The cut actor's CutsceneActorAmbientAnim written to the record (`UpdatePoseTransition` 0x007CE490).
    Pattern(u32, i32),
    Release(u32),
    ReleaseAll,
    ReleaseMarked,
    RemoveMarked,
    Remove(u32),
    /// A StageAtCurrentLocation cut's release: every one but the speaker and the player.
    ReleaseOthers(u32, u32),
}
use Op::*;

/// What one call answered: the releases it made (id and the ambient pattern handed to the restore), the records it erased,
/// and for a bind whether the binding was due.
#[derive(Debug, Default, PartialEq)]
struct Answer {
    released: Vec<(u32, i32)>,
    erased: Vec<u32>,
    binds: Option<bool>,
}

fn apply(list: &mut Participants, op: Op) -> Answer {
    let released = |r: Vec<Released>| r.iter().map(|r| (r.id, r.ambient)).collect();
    match op {
        Add(id) => {
            list.add_participant(id);
            Answer::default()
        }
        Bind(id) => Answer {
            binds: Some(list.bind_participant(id)),
            ..Answer::default()
        },
        Mark(id) => {
            list.mark(id);
            Answer::default()
        }
        Pattern(id, ambient) => {
            list.set_ambient(id, ambient);
            Answer::default()
        }
        Release(id) => Answer {
            released: released(list.release(id).into_iter().collect()),
            ..Answer::default()
        },
        ReleaseAll => Answer {
            released: released(list.release_all(false)),
            ..Answer::default()
        },
        ReleaseMarked => Answer {
            released: released(list.release_all(true)),
            ..Answer::default()
        },
        RemoveMarked => {
            let (r, erased) = list.remove_marked();
            Answer {
                released: released(r),
                erased,
                binds: None,
            }
        }
        Remove(id) => {
            let (r, listed) = list.remove(id);
            Answer {
                released: released(r.into_iter().collect()),
                erased: if listed { vec![id] } else { Vec::new() },
                binds: None,
            }
        }
        ReleaseOthers(speaker, player) => Answer {
            released: released(list.release_others(speaker, player)),
            ..Answer::default()
        },
    }
}

/// A list's case: the calls made before (`setup`), the call under test and what it answered, then the records left: listed
/// in order, the bound ones, and the marked ones (read last, by a removal of the marked).
struct Case {
    name: &'static str,
    setup: &'static [Op],
    call: Op,
    answer: Answer,
    listed: &'static [u32],
    bound: &'static [u32],
    marked: &'static [u32],
}

fn row(
    name: &'static str,
    setup: &'static [Op],
    call: Op,
    released: &[(u32, i32)],
    erased: &[u32],
    listed: &'static [u32],
    bound: &'static [u32],
    marked: &'static [u32],
) -> Case {
    let binds = matches!(call, Bind(_)).then_some(false);
    Case {
        name,
        setup,
        call,
        answer: Answer {
            released: released.to_vec(),
            erased: erased.to_vec(),
            binds,
        },
        listed,
        bound,
        marked,
    }
}

/// A bind's case: as [`row`], the bind's answer given.
fn bind_row(
    name: &'static str,
    setup: &'static [Op],
    id: u32,
    binds: bool,
    listed: &'static [u32],
    bound: &'static [u32],
    marked: &'static [u32],
) -> Case {
    let mut case = row(name, setup, Bind(id), &[], &[], listed, bound, marked);
    case.answer.binds = Some(binds);
    case
}

#[track_caller]
fn check(cases: Vec<Case>) {
    for case in cases {
        let mut list = Participants::default();
        for &op in case.setup {
            apply(&mut list, op);
        }
        assert_eq!(
            apply(&mut list, case.call),
            case.answer,
            "{}: the call's answer",
            case.name
        );
        assert_eq!(list.ids(), case.listed, "{}: listed", case.name);
        assert_eq!(list.bound_ids(), case.bound, "{}: bound", case.name);
        assert_eq!(list.remove_marked().1, case.marked, "{}: marked", case.name);
    }
}

/// When a creature is added, the conversation shall immediately list it last, unbound and unmarked, or, if it is listed,
/// clear its record's mark alone. [AddParticipant 0x007F19E0: 0x007F1A1C, 0x007F1A29, 0x007F1A2A]
#[test]
fn an_added_creature_is_listed_last_or_has_its_mark_cleared() {
    check(vec![
        row("an empty list", &[], Add(3), &[], &[], &[3], &[], &[]),
        row("after the listed", &[Bind(1)], Add(2), &[], &[], &[1, 2], &[1], &[]),
        row(
            "a marked bound one",
            &[Bind(1), Bind(2), Mark(1), Mark(2)],
            Add(1),
            &[],
            &[],
            &[1, 2],
            &[1, 2],
            &[2],
        ),
        row(
            "a marked unbound one",
            &[Add(1), Mark(1)],
            Add(1),
            &[],
            &[],
            &[1],
            &[],
            &[],
        ),
    ]);
}

/// When a cut binds a creature through the conversation, the conversation shall immediately list it bound and unmarked,
/// and answer a binding due only where its record was not bound. [BindParticipant 0x007F1E90: 0x007F1E99, 0x007F1EA8,
/// 0x007F1EAC; CutscenePlayer::BindObject 0x007CF390]
#[test]
fn a_bind_lists_the_creature_bound_and_binds_it_once() {
    check(vec![
        bind_row(
            "unlisted: appended and bound",
            &[Add(1), Add(2)],
            3,
            true,
            &[1, 2, 3],
            &[3],
            &[],
        ),
        bind_row(
            "listed unbound: in its place",
            &[Add(1), Add(2), Mark(2), Bind(3)],
            2,
            true,
            &[1, 2, 3],
            &[2, 3],
            &[],
        ),
        bind_row("bound already", &[Bind(7)], 7, false, &[7], &[7], &[]),
        bind_row(
            "bound and marked by the last cut",
            &[Bind(7), Mark(7)],
            7,
            false,
            &[7],
            &[7],
            &[],
        ),
        bind_row(
            "released since: afresh",
            &[Bind(2), Release(2)],
            2,
            true,
            &[2],
            &[2],
            &[],
        ),
        bind_row(
            "erased since: afresh",
            &[Bind(1), Mark(1), RemoveMarked],
            1,
            true,
            &[1],
            &[1],
            &[],
        ),
        bind_row(
            "removed since: afresh",
            &[Add(2), Bind(1), Remove(1)],
            1,
            true,
            &[2, 1],
            &[1],
            &[],
        ),
    ]);
}

/// When a cut unbinds a creature through the conversation, the conversation shall immediately mark its record alone,
/// listed and bound still; for a creature it does not list it shall make no record. [MarkParticipantForRemoval
/// 0x007F0770: 0x007F0775, 0x007F077C, 0x007F077E; CutscenePlayer::UnbindObject 0x007CF3D0]
#[test]
fn an_unbind_marks_the_record_alone() {
    check(vec![
        row(
            "a bound record",
            &[Bind(1), Bind(2)],
            Mark(1),
            &[],
            &[],
            &[1, 2],
            &[1, 2],
            &[1],
        ),
        row("an unbound record", &[Add(1)], Mark(1), &[], &[], &[1], &[], &[1]),
        row("marked twice", &[Bind(1), Mark(1)], Mark(1), &[], &[], &[1], &[1], &[1]),
        row("no record", &[], Mark(7), &[], &[], &[], &[], &[]),
        row(
            "no record, another listed",
            &[Add(8)],
            Mark(7),
            &[],
            &[],
            &[8],
            &[],
            &[],
        ),
    ]);
}

/// When the conversation releases a participant, the conversation shall immediately release it only if its record is
/// bound, leaving the record listed, unbound and marked. [ReleaseParticipant 0x007F0790: 0x007F07A6, 0x007F07B0,
/// 0x007F084F, 0x007F0852, 0x007F0858]
#[test]
fn a_release_lets_a_bound_record_go_and_leaves_it_listed_and_marked() {
    check(vec![
        row("bound", &[Bind(2)], Release(2), &[(2, -1)], &[], &[2], &[], &[2]),
        row(
            "released already",
            &[Bind(2), Release(2)],
            Release(2),
            &[],
            &[],
            &[2],
            &[],
            &[2],
        ),
        row("added, never bound", &[Add(1)], Release(1), &[], &[], &[1], &[], &[]),
        row(
            "unbound and marked",
            &[Add(3), Mark(3)],
            Release(3),
            &[],
            &[],
            &[3],
            &[],
            &[3],
        ),
        row("not listed", &[], Release(9), &[], &[], &[], &[], &[]),
    ]);
}

/// When the conversation releases all its participants, or all its marked ones, the conversation shall immediately
/// release each bound record so chosen in list order, erasing none. [ReleaseAllParticipants 0x007F0870: 0x007F08DD,
/// 0x007F0911]
#[test]
fn releasing_all_releases_each_bound_record_in_list_order() {
    check(vec![
        row(
            "all: the bound ones",
            &[Bind(3), Add(1), Bind(2), Pattern(2, 4)],
            ReleaseAll,
            &[(3, -1), (2, 4)],
            &[],
            &[3, 1, 2],
            &[],
            &[3, 2],
        ),
        row(
            "only the marked",
            &[Bind(1), Bind(2), Bind(3), Mark(3), Mark(1)],
            ReleaseMarked,
            &[(1, -1), (3, -1)],
            &[],
            &[1, 2, 3],
            &[2],
            &[1, 3],
        ),
        row(
            "a second time: nothing",
            &[Bind(1), Bind(2), ReleaseAll],
            ReleaseAll,
            &[],
            &[],
            &[1, 2],
            &[],
            &[1, 2],
        ),
        row(
            "the marked, a second time",
            &[Bind(1), Bind(2), ReleaseAll],
            ReleaseMarked,
            &[],
            &[],
            &[1, 2],
            &[],
            &[1, 2],
        ),
    ]);
}

/// When the conversation removes its marked participants, the conversation shall immediately release the marked bound
/// ones in list order, then erase every marked record, the others kept in order. [RemoveMarkedParticipants 0x007F12E0:
/// 0x007F12E7, 0x007F1341, 0x007F134F]
#[test]
fn removing_the_marked_releases_then_erases_them() {
    check(vec![
        row(
            "the marked in list order",
            &[Bind(5), Bind(6), Bind(7), Bind(8), Mark(8), Mark(6)],
            RemoveMarked,
            &[(6, -1), (8, -1)],
            &[6, 8],
            &[5, 7],
            &[5, 7],
            &[],
        ),
        row(
            "the unmarked kept in order",
            &[Add(1), Bind(2), Add(3), Bind(4), Mark(2)],
            RemoveMarked,
            &[(2, -1)],
            &[2],
            &[1, 3, 4],
            &[4],
            &[],
        ),
        row(
            "marked side by side, first and last",
            &[
                Add(1),
                Add(2),
                Add(3),
                Add(4),
                Add(5),
                Mark(1),
                Mark(2),
                Mark(4),
                Mark(5),
            ],
            RemoveMarked,
            &[],
            &[1, 2, 4, 5],
            &[3],
            &[],
            &[],
        ),
        row(
            "released already: erased, not released again",
            &[Bind(1), Bind(2), ReleaseAll, Add(2)],
            RemoveMarked,
            &[],
            &[1],
            &[2],
            &[],
            &[],
        ),
        row(
            "a mark with its pattern",
            &[Bind(1), Bind(2), Pattern(1, 3), Mark(1)],
            RemoveMarked,
            &[(1, 3)],
            &[1],
            &[2],
            &[2],
            &[],
        ),
        row(
            "unmarked by a bind of the next cut",
            &[
                Add(4),
                Bind(1),
                Bind(2),
                Bind(3),
                Mark(1),
                Mark(2),
                Mark(3),
                Bind(2),
                Bind(4),
            ],
            RemoveMarked,
            &[(1, -1), (3, -1)],
            &[1, 3],
            &[4, 2],
            &[4, 2],
            &[],
        ),
        row(
            "a no-cut line's speaker and partner added",
            &[Bind(1), Bind(2), Bind(3), Mark(1), Mark(2), Mark(3), Add(1), Add(4)],
            RemoveMarked,
            &[(2, -1), (3, -1)],
            &[2, 3],
            &[1, 4],
            &[1],
            &[],
        ),
        row(
            "after a StageAtCurrentLocation release",
            &[Bind(1), Bind(2), Bind(3), ReleaseOthers(2, 3), Bind(2)],
            RemoveMarked,
            &[],
            &[1],
            &[2, 3],
            &[2, 3],
            &[],
        ),
        row("nothing marked", &[Add(3)], RemoveMarked, &[], &[], &[3], &[], &[]),
    ]);
}

/// When the conversation removes a participant, the conversation shall immediately release its record if bound, then
/// erase that record alone, the others kept with their order, binding and mark. [RemoveParticipant 0x007F1370:
/// 0x007F137B, 0x007F13D5, 0x007F13DC]
#[test]
fn removing_a_participant_releases_then_erases_its_record_alone() {
    check(vec![
        row(
            "bound, with its pattern",
            &[Bind(1), Pattern(1, 4)],
            Remove(1),
            &[(1, 4)],
            &[1],
            &[],
            &[],
            &[],
        ),
        row("unbound", &[Add(1)], Remove(1), &[], &[1], &[], &[], &[]),
        row(
            "released already",
            &[Bind(2), Release(2)],
            Remove(2),
            &[],
            &[2],
            &[],
            &[],
            &[],
        ),
        row(
            "not listed",
            &[Bind(1), Add(2), Mark(2)],
            Remove(9),
            &[],
            &[],
            &[1, 2],
            &[1],
            &[2],
        ),
        row(
            "one among others",
            &[Bind(1), Bind(2), Add(3), Bind(4), Mark(4)],
            Remove(2),
            &[(2, -1)],
            &[2],
            &[1, 3, 4],
            &[1, 4],
            &[4],
        ),
    ]);
}

/// When a StageAtCurrentLocation line's cut is made, the conversation shall immediately release every bound participant
/// but the line's speaker and the conversation's player, in list order. [MakeLineCutscene 0x007F0960: 0x007F0BDC,
/// 0x007F0C15, 0x007F0C29]
#[test]
fn a_cut_staged_where_it_stands_releases_all_but_the_speaker_and_the_player() {
    const NONE: u32 = OBJECT_INVALID;
    check(vec![
        row(
            "speaker and player kept",
            &[Bind(10), Bind(11), Bind(12), Bind(13)],
            ReleaseOthers(11, 13),
            &[(10, -1), (12, -1)],
            &[],
            &[10, 11, 12, 13],
            &[11, 13],
            &[10, 12],
        ),
        row(
            "the unbound passed over",
            &[Add(10), Bind(11), Bind(12)],
            ReleaseOthers(12, NONE),
            &[(11, -1)],
            &[],
            &[10, 11, 12],
            &[12],
            &[11],
        ),
        row(
            "no player: the speaker alone",
            &[Bind(10), Bind(11), Bind(12)],
            ReleaseOthers(11, NONE),
            &[(10, -1), (12, -1)],
            &[],
            &[10, 11, 12],
            &[11],
            &[10, 12],
        ),
        row(
            "the speaker is the player",
            &[Bind(10), Bind(11), Bind(12)],
            ReleaseOthers(12, 12),
            &[(10, -1), (11, -1)],
            &[],
            &[10, 11, 12],
            &[12],
            &[10, 11],
        ),
    ]);
}

/// When a participant is released, the conversation shall immediately hand the restore the ambient pattern its cut actor
/// gave since the record's last add, first bind or release, or -1 for none. [AddParticipant 0x007F19E0: 0x007F1A04;
/// BindParticipant 0x007F1E90: 0x007F1ED3; ReleaseParticipant 0x007F0790: 0x007F084C; UpdatePoseTransition 0x007CE490]
#[test]
fn a_release_hands_on_the_pattern_the_cut_gave_since_the_record_began() {
    check(vec![
        row(
            "none given",
            &[Add(1), Bind(1)],
            Release(1),
            &[(1, -1)],
            &[],
            &[1],
            &[],
            &[1],
        ),
        row(
            "given after the bind",
            &[Bind(1), Pattern(1, 3)],
            Release(1),
            &[(1, 3)],
            &[],
            &[1],
            &[],
            &[1],
        ),
        row(
            "given before the first bind: wiped",
            &[Add(1), Pattern(1, 4), Bind(1)],
            Release(1),
            &[(1, -1)],
            &[],
            &[1],
            &[],
            &[1],
        ),
        row(
            "a bind of the bound keeps it",
            &[Add(1), Pattern(1, 4), Bind(1), Pattern(1, 6), Bind(1)],
            Release(1),
            &[(1, 6)],
            &[],
            &[1],
            &[],
            &[1],
        ),
        row(
            "an add of the listed keeps it",
            &[Bind(1), Pattern(1, 5), Add(1)],
            Release(1),
            &[(1, 5)],
            &[],
            &[1],
            &[],
            &[1],
        ),
        row(
            "bound again after a release: none",
            &[Bind(1), Pattern(1, 3), Release(1), Bind(1)],
            Release(1),
            &[(1, -1)],
            &[],
            &[1],
            &[],
            &[1],
        ),
        row(
            "no record: nothing written",
            &[Pattern(2, 3), Bind(2)],
            Release(2),
            &[(2, -1)],
            &[],
            &[2],
            &[],
            &[2],
        ),
    ]);
}

/// Whenever a creature is listed, the conversation shall give its cut actors the pose and loop time written since its
/// record's add, first bind or release, else -1 and 0.
/// [FindConversationParticipant 0x007CD250, UpdatePoseTransition 0x007CE490, UpdateFollowerAniHack 0x007D6140: 0x007D6601;
/// AddParticipant 0x007F19E0, BindParticipant 0x007F1E90, ReleaseParticipant 0x007F0790]
#[test]
fn a_records_pose_lasts_until_its_release() {
    let written = PoseRecord { pose: 4, time: 2.5 };
    // (case, the calls, whether the cut actor then writes its pose, the call after, what the record holds at the end)
    let cases: [(&str, &[Op], bool, Option<Op>, Option<PoseRecord>); 6] = [
        ("from the add", &[Add(1)], false, None, Some(PoseRecord::default())),
        ("written after the first bind", &[Bind(1)], true, None, Some(written)),
        (
            "kept by a bind of the bound",
            &[Bind(1)],
            true,
            Some(Bind(1)),
            Some(written),
        ),
        (
            "a first bind starts afresh",
            &[Add(1)],
            true,
            Some(Bind(1)),
            Some(PoseRecord::default()),
        ),
        (
            "gone at the release",
            &[Bind(1)],
            true,
            Some(Release(1)),
            Some(PoseRecord::default()),
        ),
        ("not listed", &[], true, None, None),
    ];
    for (case, setup, writes, after, held) in cases {
        let mut list = Participants::default();
        for &op in setup {
            apply(&mut list, op);
        }
        if let Some(p) = list.pose_record(1).filter(|_| writes) {
            *p = written;
        }
        if let Some(op) = after {
            apply(&mut list, op);
        }
        assert_eq!(list.pose_record(1).copied(), held, "{case}");
    }
}

/// In the dialogue mode, IsParticipant shall immediately answer 1 for a creature from its add to the conversation, bound,
/// released or marked, until its record is erased. [IsParticipant 0x0068CC30:
/// 0x0068CC45; HasParticipant 0x007F0930 over FindParticipant 0x007EF400; CCCreature::Update 0x006BE500..0x006BE51C]
#[test]
fn a_dialogue_holds_a_participant_from_its_add_until_its_record_is_erased() {
    // (case, what is done to creature `a` after its add, whether it is still a participant)
    type Step = fn(&mut World, &mut Participants, u32);
    let cases: [(&str, Step, bool); 6] = [
        ("added", |_, _, _| {}, true),
        ("added again", |w, l, a| admit(w, l, a), true),
        ("bound", |_, l, a| assert!(l.bind_participant(a)), true),
        (
            "bound, then released",
            |w, l, a| {
                assert!(l.bind_participant(a));
                let r = l.release(a).unwrap();
                let_go(w, &r);
            },
            true,
        ),
        (
            "marked, then erased",
            |w, l, a| {
                l.mark(a);
                let (_, erased) = l.remove_marked();
                erase(w, &erased);
            },
            false,
        ),
        (
            "bound, then removed",
            |w, l, a| {
                assert!(l.bind_participant(a));
                let _ = l.remove(a);
                erase(w, &[a]);
            },
            false,
        ),
    ];
    for (case, step, held) in cases {
        let (mut w, a) = world_with(ObjectType::Creature, "a", Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "other", "other", w.module(), Vec3::ZERO);
        w.ask_and_take(GameMode::Dialog, true);
        let mut list = Participants::default();
        admit(&mut w, &mut list, a);
        admit(&mut w, &mut list, b);
        step(&mut w, &mut list, a);
        assert_eq!((w.is_participant(a), w.is_frozen(a)), (held, held), "{case}");
        assert!(w.is_participant(b), "{case}: the other participant");
        assert!(!w.is_participant(other), "{case}: never listed");
    }
}

/// While the dialogue mode is left or its conversation deleted, IsParticipant shall answer 0 for every object, the
/// conversation's listed and its cut's bound included. [IsParticipant 0x0068CC30: 0x0068CC32 (+0x308); HasParticipant
/// 0x007F0930 (+0x94); Leave 0x006910D0: 0x006910FE..0x006913BA; ~Conversation 0x007F0F50: 0x007F0F80]
#[test]
fn nothing_is_a_participant_while_the_mode_is_left_or_its_conversation_deleted() {
    let (mut w, a) = world_with(ObjectType::Creature, "a", Vec3::ZERO);
    w.ask_and_take(GameMode::Explore, true);
    w.ask_and_take(GameMode::Dialog, true);
    w.insert_frozen(a);
    w.insert_scene_bound(a);
    w.conversation_state_mut().ending = true;
    assert!(!w.is_participant(a) && !w.object_in_dialog_or_cutscene(a), "deleted");
    w.conversation_state_mut().ending = false;
    assert!(w.is_participant(a));
    let mut during = None;
    w.leave_dialogue_with(|w| during = Some((w.is_participant(a), w.object_in_dialog_or_cutscene(a))));
    assert_eq!(during, Some((false, false)), "left");
    assert!(w.is_participant(a), "the answer back once left");
}

/// While a conversation other than the dialogue mode's is deleted (a bark ending), IsParticipant shall answer for the
/// mode's conversation as before: the ending byte is the deleted conversation's own, and IsParticipant asks it of the mode's
/// alone. [~Conversation 0x007F0F50: 0x007F0F80 (its own +0x94); HasParticipant 0x007F0930; IsParticipant 0x0068CC30]
#[test]
fn a_conversation_ending_beside_the_modes_leaves_its_participants_in_conversation() {
    for modes in [false, true] {
        let (mut w, owner) = world_with(ObjectType::Creature, "owner", Vec3::ZERO);
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.insert_frozen(owner);
        let file = ConversationFile {
            end: script("end"),
            ..ConversationFile::default()
        };
        let mut book = Book {
            owner,
            ..Book::default()
        };
        let library = Library::default();
        let mut talk = Talk {
            world: &mut w,
            scripts: &mut book,
            files: &library,
        };
        let mut conversation = Conversation::open(Arc::new(file), owner, OBJECT_INVALID);
        if modes {
            conversation.freeze_participants(talk.world);
        }
        conversation.end(&mut talk);
        let during = book.ran("end")[0].owner_in_conversation;
        assert_eq!(during, !modes, "the mode's own: {modes}");
        assert!(!w.conversation_state().ending, "the byte gone with the conversation");
    }
}

/// In the dialogue mode with no conversation open, IsParticipant shall immediately answer 1 for an object the dialogue's
/// cut player has bound and 0 for any other. [IsParticipant 0x0068CC30: 0x0068CC4A..0x0068CC56; CutscenePlayer::IsObjectBound
/// 0x007D05B0]
#[test]
fn with_no_conversation_the_dialogues_cut_actors_are_its_participants() {
    let (mut w, a) = world_with(ObjectType::Creature, "a", Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    w.ask_and_take(GameMode::Dialog, true);
    w.insert_scene_bound(a);
    assert!(w.is_participant(a) && w.object_in_dialog_or_cutscene(a));
    assert!(!w.is_participant(b));
}

/// When asked whether an object is in dialogue or a cutscene (the band pass, SetVisible), the game shall immediately answer
/// IsParticipant in mode 4, the cut's binding in mode 5, and 0 in every other mode. [IsObjectInDialogOrCutscene 0x005D5600: 0x005D561D, 0x005D561F, 0x005D5622, 0x005D5624, 0x005D5629; HasActor
/// 0x00691EE0, IsObjectBound 0x007D05B0]
#[test]
fn in_dialogue_or_cutscene_asks_the_modes_own_list() {
    // (case, the mode, the conversation's list holds the object, the cut has bound it, the answer)
    let cases = [
        ("dialogue: a listed one", GameMode::Dialog, true, false, true),
        ("dialogue: neither", GameMode::Dialog, false, false, false),
        ("cutscene: bound", GameMode::Cutscene, false, true, true),
        ("cutscene: listed, not bound", GameMode::Cutscene, true, false, false),
        ("cutscene: nothing bound", GameMode::Cutscene, false, false, false),
        ("explore", GameMode::Explore, true, true, false),
        ("combat", GameMode::Combat, true, true, false),
        ("dead", GameMode::Dead, true, true, false),
        ("gui", GameMode::Gui, true, true, false),
        ("fly camera", GameMode::FlyCam, true, true, false),
        ("fixed", GameMode::Fixed, true, true, false),
        ("pregame", GameMode::Pregame, true, true, false),
        ("loading", GameMode::Loading, true, true, false),
        ("movie", GameMode::Movie, true, true, false),
    ];
    for (case, mode, listed, bound, answer) in cases {
        let (mut w, a) = world_with(ObjectType::Creature, "a", Vec3::ZERO);
        w.game_mode_controller_mut().set_mode_for_test(mode);
        if listed {
            w.insert_frozen(a);
        }
        if bound {
            w.insert_scene_bound(a);
        }
        assert_eq!(w.object_in_dialog_or_cutscene(a), answer, "{case}");
    }
}
