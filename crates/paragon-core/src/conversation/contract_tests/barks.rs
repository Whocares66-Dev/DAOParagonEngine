//! The conversation's requirements: barks, the conversations the bark manager (`CAmbientDialogManager`) plays over
//! their speaker while the game goes on.

use super::*;
use crate::conversation::ambient::{
    ActiveBark, BARK_RANGE, BARK_SECONDS, BarkBuckets, BarkClear, Request, VOICED_BARK_SECONDS, arm_ambient_dialog,
    end_entry_look_ats, near_hero, play_line_look_ats, restore_order, speaker_in_dialogue,
};
use crate::conversation::tags::listener_of;
use crate::conversation::walk::start_line_of_text;
use crate::scripting::commands::names::CLEAR_AMBIENT_DIALOGS;
use crate::scripting::value::Value::{Int, Object};
use crate::test_support::{as_heard, call, conversation_written, creature};

/// A world with two creatures and a placeable in one area: the world, the speaker, the listener and the placeable.
fn bark_pair_world() -> (World, u32, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let speaker = world.add(ObjectType::Creature, "speaker", "s", area, Vec3::ZERO);
    let listener = world.add(ObjectType::Creature, "listener", "l", area, Vec3::new(2.0, 0.0, 0.0));
    let sign = world.add(ObjectType::Placeable, "sign", "p", area, Vec3::new(4.0, 0.0, 0.0));
    (world, speaker, listener, sign)
}

/// Another live bark as `Arm` and `Clear` compare it: its owner, its conversation's participants, when it was made.
type Other = (u32, &'static [u32], f64);

fn live(others: &[Other]) -> Vec<ActiveBark> {
    others
        .iter()
        .map(|&(owner, participants, started)| ActiveBark {
            owner,
            participants: participants.to_vec(),
            started,
        })
        .collect()
}

/// `Arm` for the line of the bark owned by 9, made at 1.0, said by `speaker`, the speaker near and out of any dialogue.
fn arm(speaker: u32, others: &[Other]) -> (Request, Vec<usize>) {
    arm_ambient_dialog(false, speaker, 9, 1.0, &live(others), &BarkBuckets::default(), || true)
}

/// A world with the hero, the controlled creature, at the origin of an area, and that area.
fn arm_world() -> (World, u32) {
    let mut world = World::default();
    let module = world.module();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
    world.put_in_area(hero, area);
    if let Some(h) = world.place_mut(hero) {
        h.position = Vec3::ZERO;
    }
    (world, area)
}

// ---- Birth.

/// When a dialogue reaches an ambient line, the conversation shall immediately become its owner's bark at that line,
/// the dialogue mode left without its end action. [PlayLine 0x007F1EF0: 0x007F2005..0x007F2069; EndConversation
/// 0x0068F640; StartAmbient 0x006FF9E0]
#[test]
fn a_dialogue_reaching_an_ambient_line_becomes_a_bark_without_its_end_action() {
    let mut lines = line_reply_line();
    lines.lines[2].as_mut().unwrap().ambient = true;
    let mut s = Stage::new(lines);
    s.begin();
    s.answer(0);
    assert_eq!(s.game_mode(), GameMode::Explore);
    assert!(s.book.ran("end").is_empty());
    assert!(s.barks.entry(s.owner).is_some());
    assert_eq!(s.bark_events().0, [12], "the ambient line played as the bark's");
    assert!(!s.world.is_frozen(s.owner), "a bark holds no one");
}

/// When a conversation becomes a bark, the bark manager shall immediately end the barks its owner owns or takes part
/// in, the speaker's face easing to rest, and leave the others. [StartAmbient 0x006FF9E0: Clear(owner, 0, 0) at
/// 0x006FFA0C]
#[test]
fn a_new_bark_ends_its_owners_earlier_barks() {
    // (case, the live barks, the indexes ended)
    let cases: [(&str, &[Other], &[usize]); 4] = [
        ("the bark keyed by the owner", &[(7, &[], 0.0)], &[0]),
        ("a bark the owner takes part in", &[(3, &[3, 7], 0.0)], &[0]),
        ("a bark of neither stays", &[(4, &[4, 8], 0.0)], &[]),
        (
            "several, in the map's order",
            &[(7, &[], 0.0), (3, &[3, 7], 0.0), (4, &[4, 8], 0.0)],
            &[1, 0],
        ),
    ];
    let clear = BarkClear::of(7, false);
    assert!(!clear.cancel_fade, "the flag pushed at 0x006FFA0C is 0: the face eases");
    for (case, others, ended) in cases {
        assert_eq!(clear.ended(&live(others), &BarkBuckets::default()), ended, "{case}");
    }
    // As played: the owner asks a second bark while its first stands; the first ends, its end action run.
    let mut s = Stage::new(bark_lines());
    s.begin();
    s.world.clock_mut().now += 1.0;
    s.begin();
    assert_eq!(s.book.ran("end").len(), 1, "the first bark's end action");
    assert!(s.barks.entry(s.owner).is_some(), "the second stands");
}

// ---- A line asked for (`Arm`).

/// While a dialogue runs, if a bark's speaker is one of its participants, then the bark manager shall refuse the line
/// and end no other bark. [Arm 0x006FF190: 0x006FF1E4..0x006FF227; IsParticipant 0x0068CC30]
#[test]
fn a_bark_line_of_a_dialogues_participant_is_refused() {
    let (mut w, area) = arm_world();
    let listed = w.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
    let stranger = w.add(ObjectType::Creature, "s", "s", area, Vec3::ZERO);
    w.insert_frozen(listed);
    w.enter_mode(GameMode::Explore);
    // (case, the game mode, the speaker, refused)
    let cases = [
        ("a participant in explore", GameMode::Explore, listed, false),
        ("a participant in a cutscene", GameMode::Cutscene, listed, false),
        ("a stranger in a dialogue", GameMode::Dialog, stranger, false),
        ("a participant in a dialogue", GameMode::Dialog, listed, true),
    ];
    for (case, mode, speaker, refused) in cases {
        if mode != GameMode::Explore {
            w.game_mode_controller_mut().set_mode_for_test(mode);
        }
        let in_dialogue = speaker_in_dialogue(&w, speaker);
        assert_eq!(in_dialogue, refused, "{case}");
        let older = live(&[(speaker, &[], 0.0)]);
        let (request, ended) =
            arm_ambient_dialog(in_dialogue, speaker, 9, 1.0, &older, &BarkBuckets::default(), || true);
        if refused {
            assert_eq!(
                (request, ended),
                (Request::Refused, vec![]),
                "{case}: not even an older bark ended"
            );
        } else {
            assert_eq!((request, ended), (Request::Plays, vec![0]), "{case}");
        }
    }
    // While the dialogue mode is left (its end action running) its participants are no longer named (0x0068CC32).
    let (mut w, area) = arm_world();
    let speaker = w.add(ObjectType::Creature, "s", "s", area, Vec3::ZERO);
    w.ask_and_take(GameMode::Explore, true);
    w.ask_and_take(GameMode::Dialog, true);
    w.insert_frozen(speaker);
    assert!(speaker_in_dialogue(&w, speaker));
    let mut during = None;
    w.leave_dialogue_with(|w| during = Some(speaker_in_dialogue(w, speaker)));
    assert_eq!(during, Some(false), "a bark begun in the end action is not refused");
}

/// When a bark's line is asked, the bark manager shall immediately end every older bark its speaker owns or takes part
/// in, its own bark passed over, in the map's order. [Arm 0x006FF190: 0x006FF2EE, 0x006FF2FD, 0x006FF305, EndEntry(1)
/// at 0x006FF32A]
#[test]
fn a_bark_line_ends_the_older_barks_of_its_speaker() {
    // (case, the other barks, the answer, the indexes ended); the speaker is 1, the line's bark 9 made at 1.0.
    let cases: [(&str, &[Other], Request, &[usize]); 6] = [
        (
            "an older bark keyed by the speaker",
            &[(1, &[], 0.5)],
            Request::Plays,
            &[0],
        ),
        (
            "an older bark the speaker takes part in",
            &[(5, &[1], 0.5)],
            Request::Plays,
            &[0],
        ),
        ("a bark of neither is left", &[(6, &[2, 3], 0.5)], Request::Plays, &[]),
        (
            "its own bark, newer though it is",
            &[(9, &[1], 5.0)],
            Request::Plays,
            &[],
        ),
        ("no other bark: the range alone answers", &[], Request::Plays, &[]),
        (
            "older ones met before a refusal, in the map's order, stay ended",
            &[(4, &[1], 3.0), (2, &[1], 0.5), (3, &[1], 0.25)],
            Request::Refused,
            &[1, 2],
        ),
    ];
    for (case, others, request, ended) in cases {
        assert_eq!(arm(1, others), (request, ended.to_vec()), "{case}");
    }
    // As played: a second owner's bark whose line the first bark's speaker says ends the first, its end action run.
    let mut lines = bark_lines();
    lines.lines[0].as_mut().unwrap().speaker = "crier".into();
    let mut s = Stage::new(lines);
    s.creature("crier", Vec3::new(2.0, 0.0, 0.0));
    let second = s.creature("second", Vec3::new(3.0, 0.0, 0.0));
    s.begin();
    s.world.clock_mut().now += 1.0;
    s.ask_of(second, "talk");
    s.take();
    assert!(s.barks.entry(s.owner).is_none(), "the older bark ended");
    assert!(s.barks.entry(second).is_some());
    assert_eq!(s.book.ran("end").len(), 1);
}

#[test]
fn a_refused_request_ends_only_the_two_older_conflicts_before_the_newer_one() {
    // Empty lines admit the common speaker without requesting it yet.
    let mut lines = bark_lines();
    let first = lines.lines[0].as_mut().unwrap();
    first.text = 0;
    first.speaker = "crier".into();
    let mut s = Stage::new(lines);
    let speaker = s.creature("crier", Vec3::ZERO);
    let mut owners = ["a", "b", "c", "d"].map(|tag| s.creature(tag, Vec3::ZERO));
    // Five entries put even keys in the first bucket, odd keys in the second.
    owners.sort_by_key(|&id| (id % 2, id));
    let [older, second, newer, after] = owners;
    for owner in [after, older, second] {
        s.ask_of(owner, "talk");
        s.take();
    }
    s.world.clock_mut().now += 1.0;
    s.begin();
    s.world.clock_mut().now += 1.0;
    s.ask_of(newer, "talk");
    s.take();

    let owner = s.owner;
    let accepted =
        s.with(|_, barks, talk| barks.request_line(talk, owner, speaker, OBJECT_INVALID, 2, &npc(12, &[]), ""));
    assert!(!accepted);
    assert_eq!(s.bark_events(), (vec![], vec![older, second]));
    assert_eq!(s.book.ran("end").len(), 2);
    assert!(s.barks.entry(newer).is_some() && s.barks.entry(after).is_some());
}

#[test]
fn a_barks_range_is_checked_before_the_older_barks_end_script_moves_the_hero() {
    let mut lines = bark_lines();
    lines.lines[0].as_mut().unwrap().speaker = "crier".into();
    lines.end = script("move_hero_away");
    let mut s = Stage::new(lines);
    let speaker = s.creature("crier", Vec3::ZERO);
    let second = s.creature("second", Vec3::ZERO);
    s.begin();
    assert_eq!(s.bark_events().0, [10]);
    assert!(near_hero(&s.world, speaker));
    s.world.clock_mut().now += 1.0;
    s.ask_of(second, "talk");
    s.take();
    assert!(!near_hero(&s.world, speaker));
    assert_eq!(s.bark_events(), (vec![10], vec![s.owner]));
}

/// If another bark of a line's speaker was made at the same time as the line's bark or later, then the bark manager
/// shall refuse the line. [Arm 0x006FF190: 0x006FF312..0x006FF31D `test ah, 5; jp` to 0x006FF227]
#[test]
fn a_bark_line_is_refused_for_a_newer_bark_of_its_speaker() {
    // (case, the other bark)
    let cases: [(&str, Other); 2] = [("made at the same time", (1, &[], 1.0)), ("made later", (4, &[1], 2.0))];
    for (case, other) in cases {
        assert_eq!(arm(1, &[other]), (Request::Refused, vec![]), "{case}");
    }
}

/// When a bark's line is asked, the bark manager shall show it only where its speaker is an object of the game's in the
/// controlled creature's area within 35.0 of it, the bound included; else the bark stays unshown. [Arm 0x006FF190:
/// 0x006FF35C, 0x006FF36F, 0x006FF397, 0x006FF3BF..0x006FF3CD, 0x006FF53E]
#[test]
fn a_bark_line_shows_only_near_the_controlled_creature() {
    let (mut w, area) = arm_world();
    let module = w.module();
    let elsewhere = w.add(ObjectType::Area, "b", "b", module, Vec3::ZERO);
    let at = |w: &mut World, kind: ObjectType, area: u32, p: Vec3| w.add(kind, "x", "x", area, p);
    // (case, the speaker, shown)
    let cases = [
        (
            "at the bound",
            at(&mut w, ObjectType::Creature, area, Vec3::new(BARK_RANGE, 0.0, 0.0)),
            true,
        ),
        (
            "5 m off in 3-D",
            at(&mut w, ObjectType::Creature, area, Vec3::new(0.0, 3.0, 4.0)),
            true,
        ),
        (
            "past the bound",
            at(
                &mut w,
                ObjectType::Creature,
                area,
                Vec3::new(BARK_RANGE + 0.5, 0.0, 0.0),
            ),
            false,
        ),
        (
            "in another area",
            at(&mut w, ObjectType::Creature, elsewhere, Vec3::new(1.0, 0.0, 0.0)),
            false,
        ),
        // 0x006FF366: the speaker is asked as an object (slot 6), which a placeable is.
        (
            "a placeable",
            at(&mut w, ObjectType::Placeable, area, Vec3::new(1.0, 0.0, 0.0)),
            true,
        ),
        ("an area is no object", area, false),
        ("no object", OBJECT_INVALID, false),
    ];
    for (case, speaker, shown) in cases {
        let near = near_hero(&w, speaker);
        assert_eq!(near, shown, "{case}");
        let answer = arm_ambient_dialog(false, speaker, 9, 0.0, &[], &BarkBuckets::default(), || near);
        let request = if shown { Request::Plays } else { Request::Silent };
        assert_eq!(answer, (request, vec![]), "{case}: answered true either way");
    }
    // As played: a bark owned 100 m away stands, its line not shown.
    let mut s = Stage::new(bark_lines());
    let far = s.creature("far", Vec3::new(100.0, 0.0, 0.0));
    s.ask_of(far, "talk");
    s.take();
    assert!(s.barks.entry(far).is_some());
    assert!(s.bark_events().0.is_empty());
}

// ---- A line played.

/// When a bark's line is shown, the bark manager shall keep it for 7.0 s without a voice, or for 2.0 s and then until
/// its voice ends once a voice starts. [PlayLine 0x006FE4A0: 0x006FE501, 0x006FE6D0, 0x006FE72E; Update 0x006FF570]
#[test]
fn a_bark_line_lasts_seven_seconds_or_its_voice() {
    assert_eq!((BARK_SECONDS, VOICED_BARK_SECONDS), (7.0, 2.0));
    let mut s = Stage::new(bark_lines());
    s.begin();
    s.bark_events();
    s.barks(6.9, &|_| None);
    assert!(s.bark_events().0.is_empty(), "no voice: 7 seconds");
    s.barks(0.2, &|_| None);
    assert_eq!(s.bark_events().0, [12], "the next line at 7 seconds");
    s.barks.voice_started(s.owner);
    s.barks(1.9, &|_| Some(true));
    assert!(s.bark_events().1.is_empty(), "a voice started: 2 seconds first");
    s.barks(0.2, &|_| Some(false));
    assert!(s.bark_events().1.is_empty(), "past 2 seconds, the voice still sounds");
    s.barks(0.0, &|_| Some(true));
    assert_eq!(s.bark_events().1, [s.owner], "the voice ended: the line over");
}

/// When a bark's line plays, the bark manager shall immediately turn its speaker and its listener to each other, the
/// speaker first, only where the two differ and both are creatures. [PlayLine 0x006FE4A0: 0x006FE7CB..0x006FE808]
#[test]
fn a_bark_line_turns_its_speaker_and_listener_to_each_other() {
    let (mut world, speaker, listener, sign) = bark_pair_world();
    // (case, speaker, listener, the look-ats set)
    let cases: [(&str, u32, u32, &[(u32, Option<u32>)]); 6] = [
        (
            "two creatures",
            speaker,
            listener,
            &[(speaker, Some(listener)), (listener, Some(speaker))],
        ),
        ("a speaker listening to itself", speaker, speaker, &[]),
        ("a placeable listener", speaker, sign, &[]),
        ("a placeable speaker", sign, listener, &[]),
        ("no listener object", speaker, OBJECT_INVALID, &[]),
        ("no speaker object", OBJECT_INVALID, listener, &[]),
    ];
    for (case, s, l, set) in cases {
        world.clear_look_at_writes();
        play_line_look_ats(&mut world, s, l);
        assert_eq!(conversation_written(&world), as_heard(set), "{case}");
    }
}

/// When a bark's line names a listener, the bark manager shall turn the speaker to the object of that tag, else to the
/// conversation's other party, and to no one where there is none. [Arm 0x006FF190: +8 at 0x006FF3D9; LineListener
/// 0x007F02F0: 0x007F0369, 0x007F0399]
#[test]
fn a_bark_lines_listener_is_its_tags_object_or_the_other_party() {
    let (mut world, speaker, listener, _) = bark_pair_world();
    let area = world.place(speaker).unwrap().area;
    let initiator = world.add(ObjectType::Creature, "initiator", "i", area, Vec3::new(6.0, 0.0, 0.0));
    // (case, the line's listener tag, the other party, the one the speaker is turned to)
    let cases = [
        ("the line's tag", "listener", initiator, Some(listener)),
        (
            "a tag nobody has: the other party",
            "nobody",
            initiator,
            Some(initiator),
        ),
        ("no other party (a slideshow's)", "nobody", OBJECT_INVALID, None),
    ];
    for (case, tag, other, turned_to) in cases {
        world.clear_look_at_writes();
        let heard = listener_of(&world, speaker, tag, other);
        play_line_look_ats(&mut world, speaker, heard);
        let expected: Vec<(u32, Option<u32>)> =
            turned_to.map_or_else(Vec::new, |l| vec![(speaker, Some(l)), (l, Some(speaker))]);
        assert_eq!(conversation_written(&world), as_heard(&expected), "{case}");
    }
}

// ---- The walk and the end.

/// After a bark's line is over, the bark manager shall immediately take the line's first available reply by itself and
/// play that reply's first available NPC line. [Update 0x006FF570; Conversation::Advance(-1) 0x007F1910]
#[test]
fn a_bark_walks_on_by_itself_when_its_line_is_over() {
    let mut s = Stage::new(bark_lines());
    s.begin();
    assert_eq!(s.bark_events().0, [10]);
    s.barks(BARK_SECONDS + 0.1, &|_| None);
    assert_eq!(s.bark_events(), (vec![12], vec![]), "reply 1 taken, line 2 played");
}

/// After a bark's line is over, if no reply and NPC line follow it, then the bark manager shall end the bark, its end
/// action run once with DialogIsAmbient 1. [Update 0x006FF570; EndEntry 0x006FF020; ~Conversation 0x007F0F50]
#[test]
fn a_bark_with_nothing_below_its_line_ends() {
    let mut s = Stage::new(bark_lines());
    s.begin();
    s.barks(BARK_SECONDS + 0.1, &|_| None);
    s.bark_events();
    assert!(s.book.ran("end").is_empty(), "line 2 still shows");
    s.barks(BARK_SECONDS + 0.1, &|_| None);
    assert_eq!(s.bark_events().1, [s.owner]);
    assert!(s.barks.entry(s.owner).is_none());
    let end = s.book.ran("end");
    assert_eq!(end.len(), 1);
    assert!(end[0].ambient);
}

/// When a bark ends, the bark manager shall immediately clear the look-at of its owner, then of its conversation's
/// other party, each only where it is a creature. [EndEntry 0x006FF020: 0x006FF105, 0x006FF10D, 0x006FF126, 0x006FF12E]
///
/// When a bark ends, the bark manager shall immediately clear the conversation look-at of its owner and its other
/// party, each only where its id names a creature. [EndEntry 0x006FF020: 0x006FF10D, 0x006FF12E;
/// CClientExoApp::GetCreatureById 0x005D58C0: 0x005D58E3, 0x005D58EA, 0x005D58EC..0x005D58FC]
#[test]
fn an_ended_bark_clears_the_look_at_of_its_owner_and_other_party() {
    let (mut world, speaker, listener, sign) = bark_pair_world();
    let area = world.place(speaker).unwrap().area;
    let trigger = world.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    let item = world.add(ObjectType::Item, "t", "t", area, Vec3::ZERO);
    let never = item + 1000;
    // (case, the owner, the other party, the look-ats cleared)
    let cases: [(&str, u32, u32, &[(u32, Option<u32>)]); 9] = [
        (
            "two creatures, the owner first",
            speaker,
            listener,
            &[(speaker, None), (listener, None)],
        ),
        ("a placeable owner and no other party", sign, OBJECT_INVALID, &[]),
        ("a placeable owner and a creature", sign, speaker, &[(speaker, None)]),
        (
            "an id of no object and a creature",
            OBJECT_INVALID,
            listener,
            &[(listener, None)],
        ),
        ("a placeable and an area", sign, area, &[]),
        ("a trigger and an area", trigger, area, &[]),
        ("an item and an area", item, area, &[]),
        ("no object and an id never given", OBJECT_INVALID, never, &[]),
        ("no object and a creature", OBJECT_INVALID, speaker, &[(speaker, None)]),
    ];
    for (case, owner, other, cleared) in cases {
        world.clear_look_at_writes();
        end_entry_look_ats(&mut world, owner, other);
        assert_eq!(conversation_written(&world), as_heard(cleared), "{case}");
    }
    // The pair a line set is undone after it, on the owner and the other party.
    world.clear_look_at_writes();
    play_line_look_ats(&mut world, speaker, listener);
    end_entry_look_ats(&mut world, speaker, listener);
    assert_eq!(
        conversation_written(&world),
        as_heard(&[
            (speaker, Some(listener)),
            (listener, Some(speaker)),
            (speaker, None),
            (listener, None)
        ])
    );
}

/// Whenever the game is in any mode but explore and combat, the bark manager shall never advance a bark, and shall zero
/// every bark's timer at the first such update. [Update 0x006FF570: its gate, ResetEntryTimers 0x006FE8A0]
#[test]
fn barks_stand_still_outside_explore_and_combat() {
    let mut s = Stage::new(bark_lines());
    s.begin();
    s.bark_events();
    s.world.game_mode_controller_mut().set_mode_for_test(GameMode::Gui);
    s.barks(10.0, &|_| None);
    s.barks(10.0, &|_| None);
    assert_eq!(s.bark_events(), (vec![], vec![]), "past its 7 seconds, nothing moves");
    s.world.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
    s.barks(0.0, &|_| None);
    assert_eq!(
        s.bark_events().0,
        [12],
        "the zeroed timer is over at the first open update"
    );
}

// ---- Clears.

/// When a dialogue's walk turns it into a bark after a ClearAmbientDialogs was asked, the bark manager shall end only
/// the barks that stood when it was asked: the new bark lives on. [CLEARAMBIENTDIALOGS 0x006510F0 (Clear 0x006FF8E0
/// inside the call); StartAmbient 0x006FF9E0]
#[test]
fn a_clear_asked_before_a_bark_is_made_does_not_end_it() {
    let mut s = Stage::new(bark_lines());
    s.world.bark_clears_mut().0.push(BarkClear::script(OBJECT_INVALID));
    s.begin();
    assert!(s.barks.entry(s.owner).is_some(), "made after the clear");
    assert!(
        s.world.bark_clears().0.is_empty(),
        "the clear done as the bark was made"
    );
    s.with(|_, barks, talk| barks.clear_asked(talk));
    s.barks(0.0, &|_| None);
    assert!(s.barks.entry(s.owner).is_some(), "the bark lives on");
}

/// When a script runs ClearAmbientDialogs on a creature, the bark manager shall end the barks it owns or takes part in,
/// each with its face fade cut; on OBJECT_INVALID every bark. [CLEARAMBIENTDIALOGS 0x006510F0: 0x0065111B, 0x0065111E;
/// Clear 0x006FF8E0: 0x006FF992, 0x006FF99D, 0x006FF9AD, 0x006FF9BA]
#[test]
fn clear_ambient_dialogs_ends_a_creatures_barks_or_all() {
    let (mut w, area) = crate::test_support::world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    call(&mut w, c, CLEAR_AMBIENT_DIALOGS, &[Object(c)]);
    call(&mut w, c, CLEAR_AMBIENT_DIALOGS, &[Object(OBJECT_INVALID)]);
    let [one, all] = w.bark_clears().0[..] else {
        panic!("{:?}", w.bark_clears().0)
    };
    assert_eq!((one, all), (BarkClear::of(c, true), BarkClear::script(OBJECT_INVALID)));
    assert!(one.cancel_fade && all.cancel_fade, "the flag 1 at 0x0065111E");
    // (case, the clear, the live barks, the indexes ended)
    let cases: [(&str, BarkClear, &[Other], &[usize]); 5] = [
        (
            "the bark keyed by it, not listing it",
            BarkClear::of(7, true),
            &[(7, &[], 0.0), (3, &[3], 0.0)],
            &[0],
        ),
        (
            "a bark it takes part in",
            BarkClear::of(7, true),
            &[(3, &[3, 7], 0.0), (4, &[4, 8], 0.0)],
            &[0],
        ),
        (
            "neither, left",
            BarkClear::of(7, true),
            &[(3, &[3, 8], 0.0), (4, &[], 0.0)],
            &[],
        ),
        (
            "all, whoever owns or takes part",
            all,
            &[(3, &[3], 0.0), (5, &[], 0.0), (9, &[9, 4], 0.0)],
            &[0, 1, 2],
        ),
        ("no barks", all, &[], &[]),
    ];
    for (case, clear, others, ended) in cases {
        assert_eq!(clear.ended(&live(others), &BarkBuckets::default()), ended, "{case}");
    }
}

/// When a script runs ClearAmbientDialogs, the command shall immediately answer 1, whatever it cleared.
/// [CLEARAMBIENTDIALOGS 0x006510F0: StackPushInteger(1) at 0x00651136]
#[test]
fn clear_ambient_dialogs_answers_1() {
    let (mut w, area) = crate::test_support::world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    for target in [c, OBJECT_INVALID] {
        assert_eq!(call(&mut w, c, CLEAR_AMBIENT_DIALOGS, &[Object(target)]), [Int(1)]);
    }
}

/// When an object is destroyed or the controlled creature leaves its area, the bark manager shall end that creature's
/// barks, each with its face fade cut. [~CCObject 0x0069A140, CCCreature::RemoveFromArea 0x006B6E60: Clear(id, 0, 1)]
#[test]
fn a_destroyed_or_departed_creatures_barks_end() {
    struct NoScripts;
    impl crate::scripting::events::Scripts for NoScripts {
        fn load(&mut self, _: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            None
        }
    }

    let (mut w, area) = crate::test_support::world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.destroy(c);
    assert_eq!(w.bark_clears().0, [BarkClear::of(c, true)], "destroyed");
    w.bark_clears_mut().0.clear();
    let hero = w.hero();
    crate::scripting::events::controlled_exits_area(&mut w, &mut NoScripts, &crate::game::NO_TABLES);
    assert!(w.bark_clears().0.contains(&BarkClear::of(hero, true)), "left its area");
}

/// When barks are cleared, the bark manager shall end them in the map's order, by bucket and each bucket's owners
/// ascending, a bucket taken by each insert over four entries a bucket, never given back. [Clear 0x006FF8E0: 0x006FF8FF
/// to 0x006FF985; the map's insert 0x004D5FD0: 0x004D5FDD, 0x004D5FE8, 0x004D604F; _Hash 0x00749F20]
#[test]
fn barks_are_cleared_in_the_maps_order() {
    let all = BarkClear::script(OBJECT_INVALID);
    let held = |owners: &[u32]| -> Vec<Other> { owners.iter().map(|&o| -> Other { (o, &[], 0.0) }).collect() };
    let grown = |inserts: std::ops::Range<usize>| {
        let mut b = BarkBuckets::default();
        inserts.for_each(|held| b.insert(held));
        b
    };
    // (case, the inserts made, the owners held, the indexes ended)
    let cases: [(&str, std::ops::Range<usize>, &[u32], &[usize]); 3] = [
        (
            "one bucket over four inserts: keys ascending",
            0..4,
            &[9, 2, 7, 4],
            &[1, 3, 2, 0],
        ),
        (
            "the insert over four takes a second: even keys first",
            0..5,
            &[9, 2, 7, 4, 6],
            &[1, 3, 4, 2, 0],
        ),
        (
            "the insert over eight a third: 00, then 01 and 11, then 10",
            0..9,
            &[6, 7, 8, 5, 4],
            &[4, 2, 3, 1, 0],
        ),
    ];
    for (case, inserts, owners, ended) in cases {
        assert_eq!(all.ended(&live(&held(owners)), &grown(inserts)), ended, "{case}");
    }
    // Only one owner's, in the grown map.
    let only: [Other; 4] = [(9, &[9, 7], 0.0), (2, &[2], 0.0), (7, &[], 0.0), (4, &[4, 7], 0.0)];
    assert_eq!(BarkClear::of(7, false).ended(&live(&only), &grown(0..4)), [3, 2, 0]);
    // The buckets: none under eight entries after the second, none given back to an emptied map.
    assert_eq!(grown(0..4), BarkBuckets::default());
    assert_eq!(grown(0..8), grown(0..5));
    let mut emptied = grown(0..9);
    emptied.insert(0);
    assert_eq!(emptied, grown(0..9));
    // A new bark's insert counts the entries its owner's clear left: four held, one cleared, no bucket taken.
    let four = held(&[7, 2, 4, 6]);
    let left = four.len()
        - BarkClear::of(7, false)
            .ended(&live(&four), &BarkBuckets::default())
            .len();
    let mut after = BarkBuckets::default();
    after.insert(left);
    assert_eq!(after, BarkBuckets::default(), "three left: no bucket");
    let mut before = BarkBuckets::default();
    before.insert(four.len());
    assert_ne!(before, BarkBuckets::default(), "four would take one");
}

// ---- Saves.

/// When a game is saved, the save shall immediately hold each bark as its owner, speaker, conversation name and current
/// line's text strref. [WriteToSave 0x006FE900]
#[test]
fn a_save_holds_each_bark_at_its_lines_text() {
    let mut s = Stage::new(bark_lines());
    s.begin();
    s.barks(BARK_SECONDS + 0.1, &|_| None);
    assert_eq!(
        s.barks.write_to_save(),
        [BarkSave {
            owner: s.owner,
            speaker: s.owner,
            conversation: "talk".into(),
            line_text: 12,
        }]
    );
}

/// After a load, the bark manager shall at its first open update start each saved bark again at the first line, an
/// NPC's or a player's, of its saved text; with no such line it shall start none. [Update 0x006FF570; Start 0x007F2210:
/// 0x007F22B7, 0x007F22C8, 0x007F22DC]
#[test]
fn a_loaded_bark_starts_again_at_the_first_line_of_its_text() {
    let mut s = Stage::new(bark_lines());
    s.begin();
    s.barks(BARK_SECONDS + 0.1, &|_| None);
    let saved = s.barks.write_to_save();
    s.barks = AmbientDialogs::default();
    s.barks.read_from_save(&saved);
    s.bark_events();
    s.barks(0.0, &|_| None);
    assert_eq!(s.bark_events().0, [12]);
    // The start found in a list of texts: asking's `a_start_at_a_text_takes_the_first_line_of_that_text`, the same
    // rule. A player's line of the text is the start line as an NPC's would be: only the text is compared (0x007F22B7).
    let lines = [Some(npc(4, &[1])), Some(reply(9, &[2])), Some(npc(9, &[]))];
    assert_eq!(
        start_line_of_text(lines.iter().map(|l| l.as_ref().map(|l| l.text)), 9),
        Some(1)
    );
}

/// After a load, the bark manager shall start the saved barks in this order: the first saved, then each time the last
/// left. [ReadFromSave 0x006FED90: 0x006FEDF5, 0x006FEEE6; Update 0x006FF570: SwapRemoveAt(0) 0x0071D580 at 0x006FF897]
#[test]
fn loaded_barks_start_first_then_from_the_back() {
    // (case, barks saved, the order started)
    let cases: [(&str, usize, &[usize]); 5] = [
        ("none", 0, &[]),
        ("one", 1, &[0]),
        ("two", 2, &[0, 1]),
        ("four", 4, &[0, 3, 2, 1]),
        ("five", 5, &[0, 4, 3, 2, 1]),
    ];
    for (case, n, order) in cases {
        assert_eq!(restore_order(n), order, "{case}");
    }
    for n in 1..=7 {
        let mut order = restore_order(n);
        order.sort_unstable();
        assert_eq!(order, (0..n).collect::<Vec<_>>(), "{n} saved: each once");
    }
}

/// Update 0x006FF570 drains the whole saved list on its first running update. Open 0x007EF310 needs no live owner, so
/// a missing one holds back no other bark, and its own bark is made too, its line unarmed (Arm 0x006FF190: silent).
#[test]
fn a_missing_owner_does_not_block_saved_barks() {
    let mut s = Stage::new(bark_lines());
    s.begin();
    let mut saved = s.barks.write_to_save();
    saved.push(BarkSave {
        owner: 0x123456,
        ..saved[0].clone()
    });
    s.barks = AmbientDialogs::default();
    s.barks.read_from_save(&saved);
    s.barks(0.0, &|_| None);
    assert_eq!(s.bark_events().0, [10]);
    assert!(s.barks.entry(0x123456).is_some(), "the missing owner's bark is made");
}

/// `Arm` (0x006FF190) visits the other entries in the map's order (its buckets, then the owners), so a newer bark of the
/// speaker keyed lower in the bucket refuses the line before an older one later in the bucket is ended.
#[test]
fn arm_visits_the_lower_owner_before_an_older_conflict_in_the_same_bucket() {
    assert_eq!(arm(1, &[(3, &[1], 0.25), (1, &[], 3.0)]), (Request::Refused, vec![]));
}
