//! The conversation's requirements: asking for a conversation and taking the request, from the script command
//! BeginConversation (0x0065D9A0, `CCObject::BeginConversation` 0x006976B0) and `Conversation::Open` (0x007EF310) to the
//! start line the game mode controller's take finds (`AcceptData` 0x0068FDA0, `Conversation::Start` 0x007F2210).

use super::*;
use crate::conversation::asking::{begin_conversation_initiator, conversation_name, conversation_to_open};
use crate::conversation::file::open;
use crate::conversation::line_rules::Spoken;
use crate::conversation::walk::start_line_of_text;
use crate::game_modes::game_mode_controller::GAMEMODE_CHANGE;

/// `l` with its condition the script `name`.
fn cond(mut l: Option<FileLine>, name: &str) -> Option<FileLine> {
    l.as_mut().unwrap().condition = script(name);
    l
}

/// `l` passed over (its Skip set) with its action the script `name`.
fn skipped(mut l: Option<FileLine>, name: &str) -> Option<FileLine> {
    let line = l.as_mut().unwrap();
    line.skip = true;
    line.action = script(name);
    l
}

/// `l` with its ambient byte set.
fn ambient(mut l: Option<FileLine>) -> Option<FileLine> {
    l.as_mut().unwrap().ambient = true;
    l
}

/// Whether the event 60 (GAMEMODE_CHANGE) was raised since the last look.
fn mode_changed(s: &mut Stage) -> bool {
    s.world.take_raised_now().iter().any(|(_, e)| e.kind == GAMEMODE_CHANGE)
}

/// A world with an area and an active, living creature in it; a conversation's owner.
fn live_world() -> (World, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let target = world.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
    world.set_dead_for_test(target, false);
    (world, area, target)
}

// ---- BeginConversation.

/// When BeginConversation files a request, the conversation shall run no condition, action or event until the game mode
/// controller's next update takes it, which enters mode 4 at the start line. [CCObject::BeginConversation 0x006976B0,
/// TakeRequest 0x00640C60, AcceptData 0x0068FDA0]
#[test]
fn a_request_runs_nothing_until_the_controller_takes_it() {
    let mut s = Stage::new(file(vec![cond(npc(10, &[]), "cond")], &[0]));
    s.book.returns.insert("cond", 1);
    s.ask();
    assert!(s.book.calls.is_empty(), "nothing runs as the request is filed");
    assert_eq!(s.game_mode(), GameMode::Explore);
    s.take();
    assert_eq!(s.book.calls, ["run cond"]);
    assert_eq!(s.game_mode(), GameMode::Dialog);
    assert_eq!(s.mode.shown_line(), Some(0));
}

/// The targets BeginConversation may be given.
#[derive(Clone, Copy, Debug)]
enum Target {
    Live,
    NoObject,
    Area,
    Module,
    Inactive,
    Dead,
}

/// If BeginConversation's target is no object GetObjectById finds (an area, the module), inactive or dead, then the
/// script command shall immediately ask for no conversation. [BEGINCONVERSATION 0x0065D9A0: 0x0065DAC2, 0x0065DAD1,
/// 0x0065DADC; GetObjectById 0x005D5BE0, IsActive 0x00699FA0, ForScript_IsDead 0x00695300]
#[test]
fn begin_conversation_asks_nothing_of_a_target_missing_inactive_or_dead() {
    // (case, the target, a conversation asked)
    const CASES: [(&str, Target, bool); 6] = [
        ("a live, active creature", Target::Live, true),
        ("an id naming no object", Target::NoObject, false),
        ("an area", Target::Area, false),
        ("the module", Target::Module, false),
        ("an inactive creature", Target::Inactive, false),
        ("a dead creature", Target::Dead, false),
    ];
    for (case, kind, asks) in CASES {
        let (mut world, area, live) = live_world();
        let target = match kind {
            Target::Live => live,
            Target::NoObject => live + 1000,
            Target::Area => area,
            Target::Module => world.module(),
            Target::Inactive => {
                world.activity_mut(live).unwrap().active = false;
                live
            }
            Target::Dead => {
                world.set_dead_for_test(live, true);
                live
            }
        };
        if matches!(kind, Target::Area | Target::Module) {
            world.set_dead_for_test(target, false);
            assert!(
                world.activity(target).unwrap().is_active(),
                "{case}: active, and still refused"
            );
        }
        assert_eq!(
            begin_conversation_initiator(&world, 77, target).is_some(),
            asks,
            "{case}"
        );
    }
}

/// When BeginConversation's initiator is its target, the script command shall immediately ask the conversation for the
/// controlled creature, any other initiator as given. [BEGINCONVERSATION 0x0065D9A0: 0x0065DA99, 0x0065DAA5, 0x0065DADE;
/// GetControlledCreatureId 0x005D5CA0]
#[test]
fn begin_conversation_asks_for_the_controlled_creature_where_the_target_initiates() {
    let (mut world, area, target) = live_world();
    let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let controlled = crate::game::party::selection::controlled(world.party_state());
    assert_ne!(target, controlled);
    // (case, the initiator given, the initiator asked)
    let cases = [
        ("the target itself", target, controlled),
        ("another creature", other, other),
        ("an id of no object", 77, 77),
    ];
    for (case, initiator, asked) in cases {
        assert_eq!(
            begin_conversation_initiator(&world, initiator, target),
            Some(asked),
            "{case}"
        );
    }
}

/// When BeginConversation is given a conversation's name, the script command shall immediately pass it cut at its first
/// '.'. [BEGINCONVERSATION 0x0065D9A0: find('.') 0x0065DA64, Left 0x0065DA73]
#[test]
fn begin_conversation_cuts_the_name_at_its_first_dot() {
    // (case, the name given, the name passed)
    const CASES: [(&str, &str, &str); 4] = [
        ("a file name", "den211_leliana.dlg", "den211_leliana"),
        ("several dots", "a.b.c", "a"),
        ("no dot", "plain", "plain"),
        ("empty", "", ""),
    ];
    for (case, given, passed) in CASES {
        assert_eq!(conversation_name(given), passed, "{case}");
    }
}

/// When BeginConversation is given an empty name, the conversation shall immediately open the target's own conversation;
/// a name given it opens as given. [CCObject::BeginConversation 0x006976B0: 0x00697709, 0x0069771C, 0x0069772E]
#[test]
fn an_empty_name_opens_the_targets_own_conversation() {
    let (mut world, _, target) = live_world();
    world.get_mut(target).unwrap().dialog.conversation = "own".into();
    // (case, the name given, the conversation opened)
    const CASES: [(&str, &str, &str); 2] = [("an empty name", "", "own"), ("a name given", "other", "other")];
    for (case, given, opened) in CASES {
        assert_eq!(conversation_to_open(&world, target, given), opened, "{case}");
    }
}

// ---- Open.

/// When a conversation is opened by name, the conversation shall immediately read that name's resource, ".dlg" appended
/// unless ".dlg" is anywhere in it (case-sensitive); none for an empty name. [Conversation::Open
/// 0x007EF310: 0x007EF33E, Find 0x007EF368, 0x007EF378]
#[test]
fn opening_reads_the_named_resource_with_dlg_appended() {
    // (case, the name, the resource read)
    const CASES: [(&str, &str, Option<&str>); 5] = [
        ("a bare name", "bhm_tower", Some("bhm_tower.dlg")),
        ("a name ending .dlg", "a.dlg", Some("a.dlg")),
        ("a name holding .dlg inside", "a.dlg_old", Some("a.dlg_old")),
        ("upper case is not .dlg", "a.DLG", Some("a.DLG.dlg")),
        ("an empty name", "", None),
    ];
    for (case, name, resource) in CASES {
        let mut asked = Vec::new();
        open(name, |r| {
            asked.push(r.to_owned());
            None
        });
        assert_eq!(asked, resource.into_iter().collect::<Vec<_>>(), "{case}");
    }
}

/// If the resource read is missing or not longer than 0x1C bytes beginning `GFF `, `V4.0`, then at 12 `CONV`, `V0.1`,
/// then the conversation shall immediately open nothing; otherwise it opens those bytes. [Conversation::Open 0x007EF310:
/// 0x007EF3B3, 0x007EF3CF; HasConvHeader 0x007EF150: 0x007EF154, 0x007EF15A, 0x007EF15C, 0x007EF164, 0x007EF16D,
/// 0x007EF176]
#[test]
fn a_resource_without_the_conversation_header_opens_nothing() {
    // (case, the length, four bytes written at an offset, opens); the bytes are a full header padded with zeros.
    const CASES: [(&str, usize, Option<(usize, &[u8; 4])>, bool); 13] = [
        ("a full header", 0x40, None, true),
        ("0x1D bytes", 0x1D, None, true),
        ("0x1C bytes", 0x1C, None, false),
        ("0x14 bytes", 0x14, None, false),
        ("no bytes", 0, None, false),
        ("another magic", 0x20, Some((0, b"GFX ")), false),
        ("another GFF version", 0x20, Some((4, b"V3.2")), false),
        ("another file type", 0x20, Some((12, b"UTC ")), false),
        ("another file version", 0x20, Some((16, b"V0.2")), false),
        ("a platform of zeros", 0x20, Some((8, b"\0\0\0\0")), true),
        ("the X360 platform", 0x20, Some((8, b"X360")), true),
        ("any platform", 0x20, Some((8, b"zzzz")), true),
        ("the PC platform", 0x20, Some((8, b"PC  ")), true),
    ];
    for (case, len, patch, opens) in CASES {
        let mut bytes = b"GFF V4.0PC  CONVV0.1".to_vec();
        bytes.resize(len, 0);
        if let Some((at, word)) = patch {
            bytes[at..at + 4].copy_from_slice(word);
        }
        let opened = open("a", |_| Some(bytes.clone()));
        assert_eq!(opened, opens.then_some(bytes), "{case}");
    }
    assert!(open("missing", |_| None).is_none(), "a resource not found");
}

// ---- The take.

/// The starts the take refuses: each case's file.
fn refused_starts() -> Vec<(&'static str, ConversationFile)> {
    vec![
        ("an empty starting list", file(vec![npc(10, &[])], &[])),
        (
            "every start's condition fails",
            file(vec![cond(npc(10, &[]), "cond")], &[0]),
        ),
        (
            "a start passed over whose action cannot run",
            file(
                vec![skipped(npc(10, &[1]), "missing"), reply(0, &[2]), npc(12, &[])],
                &[0],
            ),
        ),
        (
            "a start passed over that offers worded replies",
            file(vec![skipped(npc(10, &[1]), "act"), reply(11, &[])], &[0]),
        ),
        ("a blank start with nothing below", file(vec![npc(0, &[])], &[0])),
    ]
}

/// If the take finds no start line to show, then the dialogue mode shall immediately refuse the request, with no switch
/// and no event 60. [AcceptData 0x0068FDA0: 0x0068FE22; TakeRequest 0x00640C60: 0x00640DDC; Start 0x007F2210]
#[test]
fn a_take_with_no_start_line_enters_no_mode() {
    for (case, conversation) in refused_starts() {
        let mut s = Stage::new(conversation);
        s.book.fails.insert("missing");
        s.ask();
        mode_changed(&mut s);
        s.take();
        assert_eq!(s.game_mode(), GameMode::Explore, "{case}");
        assert!(!s.mode.is_playing(), "{case}");
        assert!(!mode_changed(&mut s), "{case}: no event 60");
    }
}

/// If the take finds no start line to show, then the conversation shall never run its end action: it is not deleted.
/// [AcceptData 0x0068FDA0: 0x0068FE22 clears its pointer; TakeRequest 0x00640C60: 0x00640DDC frees only the parcel]
#[test]
fn a_take_with_no_start_line_never_runs_the_end_action() {
    for (case, conversation) in refused_starts() {
        let mut s = Stage::new(conversation);
        s.book.fails.insert("missing");
        s.ask();
        s.take();
        for _ in 0..3 {
            s.update(1.0);
        }
        assert!(s.book.ran("end").is_empty(), "{case}");
    }
}

/// While a dialogue runs, the game mode controller shall take a second request only after that dialogue has ended.
/// [GameModeDialog not interruptible, slot 12; TakeRequest 0x00640C60]
#[test]
fn a_second_request_waits_for_the_dialogue_before_it() {
    let mut s = Stage::new(line_reply_line());
    s.ask();
    s.take();
    s.ask();
    s.take();
    assert_eq!(s.mode.shown_line(), Some(0), "the second waits");
    s.voice(None);
    s.update(1.0);
    assert!(s.select(0));
    s.update(0.0);
    s.voice(None);
    s.update(1.0);
    assert_eq!(s.mode.replies(), [Reply::Continue]);
    s.skip();
    s.update(0.0);
    assert_eq!(s.book.ran("end").len(), 1, "the first ended");
    s.take();
    assert!(s.mode.is_playing(), "the second is taken after it");
    assert_eq!(s.mode.shown_line(), Some(0));
}

/// A case of the start line's choice: the lines, the starting list, the line shown (none: refused) and the conditions run.
struct Choice {
    case: &'static str,
    lines: Vec<Option<FileLine>>,
    starts: &'static [u32],
    shown: Option<u32>,
    ran: &'static [&'static str],
}

fn choice(
    case: &'static str,
    lines: Vec<Option<FileLine>>,
    starts: &'static [u32],
    shown: Option<u32>,
    ran: &'static [&'static str],
) -> Choice {
    Choice {
        case,
        lines,
        starts,
        shown,
        ran,
    }
}

/// When the take looks for the start line, the conversation shall immediately take the first available NPC line of the
/// starting list in that list's order, running no condition after it. [FirstAvailableStart 0x007F14D0: 0x007F156E,
/// 0x007F1611; FirstAvailable 0x007F1100: 0x007F11B5, 0x007F11C8]
#[test]
fn the_start_line_is_the_first_available_npc_line_of_the_starting_list() {
    let three = || {
        vec![
            cond(npc(10, &[]), "yes"),
            cond(npc(11, &[]), "no"),
            cond(npc(12, &[]), "yes"),
        ]
    };
    let starting_reply = || vec![cond(reply(10, &[]), "yes"), npc(11, &[])];
    let cases = [
        choice(
            "the list's order, not the index",
            three(),
            &[1, 2, 0],
            Some(2),
            &["run no", "run yes"],
        ),
        choice(
            "a line outside the list is no candidate",
            three(),
            &[1],
            None,
            &["run no"],
        ),
        choice(
            "nothing tested after the one found",
            three(),
            &[0, 1, 2],
            Some(0),
            &["run yes"],
        ),
        choice(
            "a reply among the starts passed over unasked",
            starting_reply(),
            &[0, 1],
            Some(1),
            &[],
        ),
        choice("a reply alone in the list", starting_reply(), &[0], None, &[]),
    ];
    for c in cases {
        let mut s = Stage::new(file(c.lines, c.starts));
        s.book.returns.insert("yes", 1);
        s.book.returns.insert("no", 0);
        s.ask();
        s.take();
        assert_eq!(s.mode.shown_line(), c.shown, "{}", c.case);
        assert_eq!(s.book.calls, c.ran, "{}", c.case);
    }
}

/// The owner, an inactive creature "a" and an active "b", for the probe's switches.
fn probe_world() -> (World, u32, u32, u32) {
    let (mut world, area, owner) = live_world();
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::new(1.0, 0.0, 0.0));
    let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::new(2.0, 0.0, 0.0));
    world.activity_mut(a).unwrap().active = false;
    (world, owner, a, b)
}

/// `Conversation::Start`'s probe over line 0 of `lines`, the count of lines passed over `passed` before it (text 0 is the
/// only empty text): the start line it found, the scripts it ran, and the walk's record after it.
fn probe(world: &mut World, owner: u32, lines: &[Option<FileLine>], passed: u32) -> (Option<u32>, Book, Spoken) {
    let mut book = Book {
        owner,
        ..Book::default()
    };
    book.fails.insert("missing");
    let file = ConversationFile {
        lines: lines.to_vec(),
        starts: vec![0],
        ..ConversationFile::default()
    };
    let mut conversation = Conversation::open(Arc::new(file), owner, OBJECT_INVALID);
    conversation.spoken_mut().passed = passed;
    let library = Library::default();
    let mut talk = Talk {
        world,
        scripts: &mut book,
        files: &library,
    };
    conversation.start(&mut talk, &mut AmbientDialogs::default());
    let said = conversation.spoken_mut().clone();
    (conversation.start_line(), book, said)
}

/// When the take's probe meets a start line that shows (ambient, or worded), the conversation shall immediately keep it as
/// the start line with none of its switches, marks or action done. [PlayLine 0x007F1EF0 with +0x3C -1: 0x007F1F2B,
/// 0x007F1F5B, 0x007F1F84, 0x007F1F92]
#[test]
fn the_probe_keeps_a_start_line_that_shows_undone() {
    // (case, ambient, text, the count passed over before, after); a non-ambient start sets it to 0, an ambient one keeps it.
    const CASES: [(&str, bool, u32, u32, u32); 3] = [
        ("a worded line", false, 5, 5, 0),
        ("a blank ambient line", true, 0, 5, 5),
        ("a worded ambient line", true, 5, 3, 3),
    ];
    for (case, ambient, text, before, after) in CASES {
        let (mut world, owner, a, b) = probe_world();
        let mut start = npc(text, &[]);
        let l = start.as_mut().unwrap();
        l.ambient = ambient;
        l.visibility = 1;
        l.action = script("act");
        l.switches = vec![("a".into(), 1), ("a".into(), 2), ("b".into(), 3), ("b".into(), 4)];
        let (found, book, said) = probe(&mut world, owner, &[start], before);
        assert_eq!(found, Some(0), "{case}");
        assert_eq!(said.passed, after, "{case}");
        assert!(
            said.used.is_empty() && book.calls.is_empty(),
            "{case}: not marked, no action"
        );
        let actives: Vec<bool> = [a, b].iter().map(|&i| world.activity(i).unwrap().active).collect();
        assert_eq!(actives, [false, true], "{case}: no switch");
    }
}

/// A case of the probe passing over its start: the lines, what it finds, the scripts run, the count passed over after
/// and the once-a-conversation lines marked.
type Passing = (
    &'static str,
    Vec<Option<FileLine>>,
    Option<u32>,
    &'static [&'static str],
    u32,
    &'static [u32],
);

/// When the take's probe meets a start line passed over, the conversation shall immediately count, mark and act it, count
/// it again as it offers no worded reply, and go on through its first available empty reply to that reply's first
/// available NPC child. [PlayLine 0x007F1EF0: 0x007F1FA3, 0x007F2165, 0x007F2170, 0x007F2177; OfferReplies 0x007F1A40:
/// 0x007F1E70; Advance 0x007F1910]
#[test]
fn the_probe_passes_over_a_start_that_does_not_show() {
    let mut once = skipped(npc(10, &[]), "missing");
    once.as_mut().unwrap().visibility = 1;
    let mut switching = skipped(npc(10, &[1]), "act");
    switching.as_mut().unwrap().switches = vec![("b".into(), 3)];
    let cases: [Passing; 4] = [
        (
            "an empty reply leads on to the line below",
            vec![skipped(npc(10, &[1]), "act"), reply(0, &[2]), npc(5, &[])],
            Some(2),
            &["run act"],
            0,
            &[],
        ),
        (
            "a blank line without the ambient byte, then an ambient one: counted by PlayLine and by OfferReplies",
            vec![npc(0, &[1]), ambient(npc(0, &[]))],
            Some(1),
            &[],
            2,
            &[],
        ),
        (
            "its switches at the line's start do not act",
            vec![switching, npc(5, &[])],
            Some(1),
            &["run act"],
            0,
            &[],
        ),
        (
            "marked before its action fails",
            vec![once],
            None,
            &["run missing"],
            1,
            &[0],
        ),
    ];
    for (case, lines, found, ran, passed, used) in cases {
        let (mut world, owner, _, b) = probe_world();
        let (probed, book, said) = probe(&mut world, owner, &lines, 0);
        assert_eq!(probed, found, "{case}");
        assert_eq!(book.calls, ran, "{case}");
        assert_eq!(said.passed, passed, "{case}");
        let mut marked: Vec<u32> = said.used.into_iter().collect();
        marked.sort_unstable();
        assert_eq!(marked, used, "{case}");
        assert!(world.activity(b).unwrap().active, "{case}: b not deactivated");
    }
}

/// If the start line the take finds is ambient, then the dialogue mode shall immediately refuse mode 4, the line played
/// as a bark over its speaker, holding no one. [AcceptData 0x0068FDA0, Start 0x007F2210:
/// 0x007F2342; PlayStartLine 0x007F2370, StartAmbient 0x006FF9E0, CAmbientDialogManager::PlayLine 0x006FE4A0]
#[test]
fn an_ambient_start_plays_as_a_bark() {
    let after_a_failed_start = file(vec![cond(npc(5, &[]), "no"), ambient(npc(6, &[]))], &[0, 1]);
    // (case, the conversation, the text played over the speaker)
    let cases = [
        ("an ambient start", bark_lines(), 10),
        ("an ambient start after one that fails", after_a_failed_start, 6),
    ];
    for (case, conversation, text) in cases {
        let mut s = Stage::new(conversation);
        s.ask();
        s.take();
        assert_eq!(s.game_mode(), GameMode::Explore, "{case}");
        assert!(!s.mode.is_playing(), "{case}");
        assert!(s.barks.entry(s.owner).is_some(), "{case}");
        assert_eq!(s.bark_events().0, [text], "{case}");
        assert!(!s.world.is_frozen(s.owner), "{case}: a bark holds no one");
    }
}

/// When a saved bark is started again at a text strref, the conversation shall immediately take the list's first line of
/// that text, NPC line or reply, as its start line; none where no line has it. [Start 0x007F2210 with +0x40
/// set: 0x007F22B7, 0x007F22C8, 0x007F22DC]
#[test]
fn a_start_at_a_text_takes_the_first_line_of_that_text() {
    // (case, each line's text in the list's order, none for a line the list lacks; the start line)
    let cases: [(&str, Vec<Option<u32>>, Option<u32>); 6] = [
        ("the earliest of two", vec![Some(9), Some(9)], Some(0)),
        (
            "the first of it after others",
            vec![Some(1), Some(2), Some(9), Some(3), Some(9)],
            Some(2),
        ),
        ("past a line the list lacks", vec![None, Some(9)], Some(1)),
        (
            "a reply's text as an NPC line's",
            vec![Some(4), Some(9), Some(9)],
            Some(1),
        ),
        ("no line of that text", vec![Some(1), Some(2), None], None),
        ("an empty list", vec![], None),
    ];
    for (case, texts, start) in cases {
        assert_eq!(start_line_of_text(texts, 9), start, "{case}");
    }
}

/// In mode 4, the dialogue mode shall keep saving off. [GameModeDialog constructor 0x00690E70, its disables-saving byte]
#[test]
fn saving_is_off_while_a_dialogue_runs() {
    let mut s = Stage::new(line_reply_line());
    s.ask();
    s.take();
    assert!(!s.world.interface().saving_flag);
}
