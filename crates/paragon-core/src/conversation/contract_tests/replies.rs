//! The conversation's requirements: a shown line on screen, its voice and close-up, the replies the dialogue mode
//! (`GameModeDialog`) offers and how they read, and the player's two inputs (a reply chosen, skip).

use super::*;
use crate::conversation::dialogue_mode::SelectReplyError;
use crate::conversation::line_rules::{NO_REPLY, continue_waits_for_click, offered_replies};
use crate::conversation::text::{plain_line, reply_icon_label, reply_text};
use crate::conversation::voice::{VoiceOverName, build_voice_over_name, voice_female};
use crate::game_modes::staging::{
    EntryStep, LINE_LEAD, LineTimer, SHOT_DISTANCE, cut_line_length, dialogue_shot, entry_steps, line_length,
};
use std::cell::RefCell;

/// The gender the voice compares the party leader's with: 2, a woman (`BuildVoiceOverName` 0x007F2B70, `CMP ..., 2` at
/// 0x007F2C2A).
const FEMALE: i32 = 2;

/// The continue's text as the talk table gives string 181162.
const CONTINUE: &str = "(Continue.)";

/// A reply as `offered_replies` asks it: (has text, fast path).
type ReplyInfo = fn(u32) -> (bool, bool);

// ---- The replies offered.

/// When a shown line's time is up, the dialogue mode shall immediately offer its available replies with text in file
/// order, the first fast-path one moved to the top. [OfferReplies 0x007F1A40; ShowResponses 0x00690B70: 0x00690D0D,
/// 0x00690E00, 0x00690E2A]
#[test]
fn the_replies_offered_are_the_worded_ones_fast_path_first() {
    // Index 0 and 3 have no text; 4 is fast path (the first table), 3 and 5 fast path (the second).
    let worded: ReplyInfo = |i| (i != 0 && i != 3, i == 4);
    let all_fast_3_5: ReplyInfo = |i| (true, i == 3 || i == 5);
    let plain: ReplyInfo = |_| (true, false);
    // (case, the available replies, ambient, the reply info, what is offered)
    let cases: [(&str, &[u32], bool, ReplyInfo, &[u32]); 7] = [
        ("empty ones go where any has text", &[0, 1, 2], false, worded, &[1, 2]),
        ("the fast path to the top", &[1, 2, 4], false, worded, &[4, 1, 2]),
        (
            "a second fast path keeps its place",
            &[1, 2, 3, 4, 5],
            false,
            all_fast_3_5,
            &[3, 1, 2, 4, 5],
        ),
        ("no fast path: the file's order", &[4, 2, 7], false, plain, &[4, 2, 7]),
        (
            "no cap: nine offered",
            &[1, 2, 3, 4, 5, 6, 7, 8, 9],
            false,
            plain,
            &[1, 2, 3, 4, 5, 6, 7, 8, 9],
        ),
        (
            "a bark keeps every reply whatever its text",
            &[0, 3],
            true,
            worded,
            &[0, 3],
        ),
        ("a bark's line with none: the continue", &[], true, worded, &[NO_REPLY]),
    ];
    for (case, available, ambient, info, offered) in cases {
        assert_eq!(offered_replies(available, ambient, info), offered, "{case}");
    }
    // As played: worded reply 1, empty 2, fast-path 3, and 4 whose condition fails.
    let mut fast = Some(reply(13, &[]));
    fast.as_mut().unwrap().fast_path = true;
    let mut hidden = Some(reply(14, &[]));
    hidden.as_mut().unwrap().condition = script("no");
    let lines = vec![
        Some(npc(10, &[1, 2, 3, 4])),
        Some(reply(11, &[])),
        Some(reply(0, &[])),
        fast,
        hidden,
    ];
    let mut s = Stage::new(file(lines, &[0]));
    s.book.returns.insert("no", 0);
    s.begin();
    s.voice(Some(1.0));
    s.update(1.0);
    assert_eq!(s.mode.replies(), [Reply::Line(3), Reply::Line(1)]);
}

/// If a shown line has no available reply with text, then the dialogue mode shall offer one continue: its first empty
/// available reply, or the continue of no reply where it has none available. [OfferReplies 0x007F1A40: 0x007F1AA0;
/// ShowResponses 0x00690B70: 0x00690BF5]
#[test]
fn a_line_with_no_worded_reply_offers_one_continue() {
    let worded: ReplyInfo = |i| (i != 0 && i != 3, i == 4);
    let fast_empty: ReplyInfo = |_| (false, true);
    // (case, the available replies, the reply info, what is offered)
    let cases: [(&str, &[u32], ReplyInfo, &[u32]); 4] = [
        ("a lone empty reply", &[0], worded, &[0]),
        ("several empty: the first alone", &[0, 3], worded, &[0]),
        ("no reply available: the continue of none", &[], worded, &[NO_REPLY]),
        (
            "the continue of none is not moved for a fast path",
            &[],
            fast_empty,
            &[NO_REPLY],
        ),
    ];
    for (case, available, info, offered) in cases {
        assert_eq!(offered_replies(available, false, info), offered, "{case}");
    }
}

// ---- When they are offered.

/// After a line is shown, the dialogue mode shall offer its replies at the update that brings its length less 0.3 s to
/// 0 or below, none below 0: its voice's length, 1.0 for NoVOIngame, or the cut's run time. [ShowLine 0x0068E250:
/// 0x0068E5C4..0x0068E5FF, 0x0068E944, 0x0068EC1F; Update 0x0068DDD0: 0x0068E1DD, 0x0068E1FD]
#[test]
fn the_replies_come_at_the_lines_length_less_the_lead() {
    // (case, the line's length, the seconds its timer holds until the offer)
    struct Case(&'static str, f32, f32);
    let cases = [
        Case("a voice of 1.0 s", line_length(1.0, false), 0.7),
        Case("a voice of 4.3 s", line_length(4.3, false), 4.0),
        Case("NoVOIngame: 1.0 s", line_length(4.3, true), 0.7),
        Case("a cut of 9.3 s", cut_line_length(9.3, false, true), 9.0),
        Case(
            "a cut playing until its NoVOIngame voice: 1.0 s",
            cut_line_length(9.3, true, true),
            0.7,
        ),
        Case(
            "a cut playing until a voice: its run time",
            cut_line_length(9.3, true, false),
            9.0,
        ),
    ];
    for Case(case, length, until) in cases {
        let mut timer = LineTimer::default();
        timer.show(Some(length));
        assert!((timer.seconds() - until).abs() < 1e-5, "{case}: {}", timer.seconds());
        assert!(!timer.tick(until - 0.05), "{case}: not before");
        assert!(timer.tick(0.1), "{case}: offered");
        assert!(!timer.tick(1.0), "{case}: offered once");
    }
    // No voice: 0 after the lead, offered at the first update, one of no seconds included.
    let mut timer = LineTimer::default();
    timer.show(Some(line_length(0.0, false)));
    assert!(timer.tick(0.0), "a timer at exactly 0 offers");
    // A timer that lands on exactly 0 offers on that update, not the next.
    let mut timer = LineTimer::default();
    timer.show(Some(1.0 + LINE_LEAD));
    assert!(!timer.tick(0.5));
    assert!(timer.tick(0.5));
    // As played: a voice of 1.0 s, offered by 0.8 s and not at 0.5 s.
    let mut s = Stage::new(file(vec![Some(npc(10, &[1])), Some(reply(11, &[]))], &[0]));
    s.begin();
    s.voice(Some(1.0));
    s.update(0.5);
    assert!(!s.mode.offered(), "0.2 s left of 0.7");
    s.update(0.3);
    assert!(s.mode.offered());
}

/// If a shown line writes no length (a slideshow's, or one whose speaker object does not exist), then the dialogue mode
/// shall take the 0.3 s lead off what its timer held, none below 0. [ShowLine 0x0068E250: 0x0068E485, 0x0068E728,
/// 0x0068EC1F; the constructor's 0 at 0x00691011]
#[test]
fn a_line_without_a_length_keeps_its_timers_rest() {
    let mut timer = LineTimer::default();
    timer.show(None);
    assert_eq!(timer.seconds(), 0.0, "a slideshow's first line: the constructor's 0");
    timer.show(Some(line_length(4.3, false)));
    assert!((timer.seconds() - 4.0).abs() < 1e-6);
    timer.show(None);
    assert!(
        (timer.seconds() - 3.7).abs() < 1e-6,
        "cut short by a reply: its rest less the lead"
    );
    timer.offer();
    timer.show(None);
    assert_eq!(timer.seconds(), 0.0, "after an offer, none below 0");
    assert!(!timer.offered());
    assert!(timer.tick(0.016), "offered at the next update");
}

/// When a shown line's cut finishes before its timer, the dialogue mode shall offer its replies at that update, once.
/// [Update 0x0068DDD0: 0x0068DE7B, 0x0068DE8E, 0x0068DE9D, 0x0068E1DD]
#[test]
fn a_finished_cut_offers_its_lines_replies_at_once() {
    let mut timer = LineTimer::default();
    timer.show(Some(cut_line_length(9.0, false, false)));
    assert!(!timer.tick(1.0), "the cut's timer runs on");
    assert!(timer.offer(), "offered on the update the cut finished");
    assert!(timer.offered());
    assert!(!timer.offer(), "offered once");
    assert!(!timer.tick(10.0), "the timer counts no more");
}

// ---- The continue and the player's inputs.

/// If a voiced line offers a lone continue, then the dialogue mode shall take it at the update after its voice ends,
/// and never on a click. [Update 0x0068DDD0; HandleMessage_SelectResponseMessage 0x0068D050]
#[test]
fn a_voiced_lines_lone_continue_is_taken_when_its_voice_ends() {
    let lines = vec![Some(npc(10, &[1])), Some(reply(0, &[2])), Some(npc(12, &[]))];
    let mut s = Stage::new(file(lines, &[0]));
    s.begin();
    s.voice(Some(2.0));
    s.update(1.8);
    assert_eq!(s.mode.replies(), [Reply::Line(1)]);
    assert!(!s.select(0), "a continue under a voice is not clicked");
    s.update(0.1);
    assert_eq!(s.mode.shown_line(), Some(0), "the voice still sounds");
    s.update(0.2);
    s.update(0.0);
    assert_eq!(s.mode.shown_line(), Some(2), "taken once the voice ended");
}

/// Each run of `ShowResponses` shall be told the host, which tells the movie's observers of the replies and of the
/// ready flag at each: a shown line's empty list, its offer, and the offer of a line passed over that its continue,
/// taken by itself, walks into with no line shown between (a line cut's followers, their Skip set: the Dalish origin's
/// hunters). [PlayLine 0x007F1EF0; OfferReplies 0x007F1A40; ShowResponses 0x00690B70; ClearResponses 0x00690700]
#[test]
fn each_run_of_show_responses_is_told_the_host() {
    use crate::gui::ResponsesShown;
    let mut passed_over = npc(11, &[3, 4]);
    passed_over.skip = true;
    let lines = vec![
        Some(npc(10, &[1])),
        Some(reply(0, &[2])),
        Some(passed_over),
        Some(reply(20, &[])),
        Some(reply(21, &[])),
    ];
    let mut s = Stage::new(file(lines, &[0]));
    s.world.forget_told::<ResponsesShown>();
    s.begin();
    assert_eq!(
        s.world.take_told::<ResponsesShown>().len(),
        1,
        "the shown line's empty list"
    );
    s.voice(Some(2.0));
    s.update(1.8);
    assert_eq!(s.mode.replies(), [Reply::Line(1)]);
    assert_eq!(s.world.take_told::<ResponsesShown>().len(), 1, "the line's offer");
    s.update(0.3);
    s.update(0.0);
    assert_eq!(s.mode.shown_line(), Some(0), "no line shown since");
    assert_eq!(s.mode.replies(), [Reply::Line(3), Reply::Line(4)]);
    assert!(s.mode.offered());
    assert_eq!(
        s.world.take_told::<ResponsesShown>().len(),
        1,
        "the offer of the line passed over is a run of its own"
    );
}

/// After the dialogue mode takes a continue by itself, the dialogue mode shall refuse a reply chosen for 1.0 s.
/// [Update 0x0068DDD0: +0x258 = 1.0 at 0x0068DF4A and 0x0068DEA4; HandleMessage_SelectResponseMessage 0x0068D050]
#[test]
fn a_reply_is_refused_for_a_second_after_a_continue_taken_by_itself() {
    let lines = vec![
        Some(npc(10, &[1])),
        Some(reply(0, &[2])),
        Some(npc(12, &[3])),
        Some(reply(13, &[])),
    ];
    let mut s = Stage::new(file(lines, &[0]));
    s.begin();
    s.voice(Some(2.0));
    for dt in [1.8, 0.1, 0.2, 0.0] {
        s.update(dt);
    }
    s.voice(None);
    s.update(0.0);
    assert!(s.mode.offered());
    assert!(!s.select(0), "within the second");
    s.update(1.0);
    assert!(s.select(0), "after it");
}

/// If a NoVOIngame line offers a lone continue, then the dialogue mode shall make it wait for its click, unless the
/// line's cut plays on past its voice. [OfferReplies 0x007F1E19; ShowResponses 0x00690B70: 0x00690BB4; AddResponse
/// 0x00690810]
#[test]
fn a_no_voice_lines_continue_waits_for_its_click() {
    // (case, NoVOIngame, the cut's play-until-voice byte, waits)
    let cases = [
        ("NoVOIngame, no cut", true, None, true),
        ("NoVOIngame, a cut playing until its voice", true, Some(true), true),
        ("NoVOIngame, a cut playing on past its voice", true, Some(false), false),
        ("voiced, no cut", false, None, false),
        ("voiced, a cut", false, Some(true), false),
    ];
    for (case, no_vo, cut, waits) in cases {
        assert_eq!(continue_waits_for_click(no_vo, cut), waits, "{case}");
    }
    let mut quiet = Some(npc(10, &[]));
    quiet.as_mut().unwrap().no_vo_in_game = true;
    let mut s = Stage::new(file(vec![quiet], &[0]));
    s.begin();
    s.voice(None);
    s.update(0.6);
    assert!(!s.mode.offered());
    s.update(0.2);
    assert_eq!(s.mode.replies(), [Reply::Continue]);
    assert!(s.mode.continue_waits_for_click(false));
    assert!(s.select(0), "its click is taken");
    s.update(0.0);
    assert!(!s.mode.is_playing(), "the continue goes on to no line");
}

/// When the player skips, the dialogue mode shall immediately offer the line's replies, and take a lone continue
/// synchronously inside the skip call (never waiting for the next update). [HandleMessage_SkipDialogMessage 0x0068DC10:
/// 0x0068DCE6, 0x0068DD89]
#[test]
fn a_skip_offers_the_replies_at_once_and_takes_a_continue() {
    // Worded reply: offered immediately inside skip, staying on line 0.
    let worded = vec![Some(npc(10, &[1])), Some(reply(11, &[2])), Some(npc(12, &[]))];
    let mut s = Stage::new(file(worded, &[0]));
    s.begin();
    s.voice(Some(5.0));
    s.skip();
    assert!(s.mode.offered(), "worded reply offered in the call");
    assert_eq!(s.mode.shown_line(), Some(0));

    // Lone empty continue: offered and taken synchronously inside skip, advancing to line 2 immediately.
    let lines = vec![Some(npc(10, &[1])), Some(reply(0, &[2])), Some(npc(12, &[]))];
    let mut s = Stage::new(file(lines, &[0]));
    s.begin();
    s.voice(Some(5.0));
    s.skip();
    assert_eq!(s.mode.shown_line(), Some(2), "continue taken synchronously in skip");
}

/// Once the dialogue mode is finished, the dialogue mode shall refuse any reply chosen, a worded one in range included.
/// [HandleMessage_SelectResponseMessage 0x0068D050: +0x2BC, 0x0068D0A0]
#[test]
fn a_finished_dialogue_refuses_a_reply_chosen() {
    let lines = vec![Some(npc(10, &[1])), Some(reply(11, &[]))];
    let mut s = Stage::new(file(lines, &[0]));
    s.begin();
    s.voice(None);
    s.update(1.0);
    assert!(s.select(0));
    s.update(0.0);
    assert!(!s.mode.is_playing());
    assert!(matches!(
        s.mode
            .select(&s.library, s.world.mode_states().dialog.finished, false, 0),
        Err(SelectReplyError::NoConversation)
    ));
}

/// When `dialog.finished` is set while the conversation is still held until `Leave` (e.g. a bark's
/// `AbortConversation`), `select`, `skip`, and `update` shall do nothing on the aborted dialogue.
/// [HandleMessage_SelectResponseMessage 0x0068D050; HandleMessage_SkipDialogMessage 0x0068DC10; Update 0x0068DDD0]
#[test]
fn an_aborted_dialogue_with_finished_set_ignores_select_skip_and_update() {
    use crate::conversation::dialogue_mode::SkipDialog;
    let lines = vec![Some(npc(10, &[1])), Some(reply(0, &[2])), Some(npc(12, &[]))];
    let mut s = Stage::new(file(lines, &[0]));
    s.begin();
    s.voice(Some(5.0));
    s.world.mode_states_mut().dialog.finished = true;

    assert!(s.mode.is_playing(), "conversation stays held until Leave");
    assert_eq!(
        s.mode
            .select(&s.library, s.world.mode_states().dialog.finished, false, 0),
        Err(SelectReplyError::NoConversation)
    );
    let skipped = s.with(|mode, barks, talk| mode.skip(talk, barks, None));
    assert_eq!(skipped, SkipDialog::Ignored);
    // The mode's update alone: the controller's update at the next frame's head leaves a finished mode, its screen
    // with it.
    s.with(|mode, barks, talk| mode.update(talk, barks, 10.0, 10.0, Default::default(), false));
    assert_eq!(
        s.mode.shown_line(),
        Some(0),
        "update does not advance or offer on finished dialog"
    );
    assert!(!s.mode.offered());
}

/// Passed-over chains: when a shown line's continue walks through a passed-over node (setting `lineTimer = 0.0`) into
/// another passed-over node that offers worded replies, replies are immediately offered and selectable despite
/// `lineTimer == 0.0`; and if a later `offer_shown` finds those replies unavailable (`ReplyOffer::PassedOn`), it
/// advances through `Advance(first)` instead of stalling. [OfferReplies 0x007F1A40; ShowResponses 0x00690B70;
/// HandleMessage_SelectResponseMessage 0x0068D050]
#[test]
fn passed_over_chain_offers_immediately_and_advances_on_passed_on() {
    let make_lines = || {
        let mut pass_a = npc(0, &[3]);
        pass_a.skip = true;
        let mut pass_b = npc(0, &[5, 6]);
        pass_b.skip = true;
        let mut conditional_worded = reply(20, &[7]);
        conditional_worded.condition = script("show_worded");
        vec![
            Some(npc(10, &[1])),      // 0: shown line
            Some(reply(0, &[2])),     // 1: empty continue -> pass_a
            Some(pass_a),             // 2: passed over -> empty reply 3 -> pass_b (calls passed_on, timer = 0.0)
            Some(reply(0, &[4])),     // 3: empty continue -> pass_b
            Some(pass_b),             // 4: passed over -> conditional worded 5, empty continue 6
            Some(conditional_worded), // 5: worded reply gated by script
            Some(reply(0, &[7])),     // 6: empty continue -> line 7
            Some(npc(12, &[])),       // 7: next shown line
        ]
    };

    // Case 1: immediately selectable on the frame passed_on() left lineTimer == 0.0.
    let mut s = Stage::new(file(make_lines(), &[0]));
    s.book.returns.insert("show_worded", 1);
    s.begin();
    s.voice(None);
    s.update(1.0);
    s.skip();
    assert_eq!(s.mode.shown_line(), Some(0));
    assert_eq!(s.mode.replies(), [Reply::Line(5)]);
    assert!(s.mode.offered(), "replies offered immediately despite lineTimer == 0.0");
    assert!(!s.mode.cut_holds_replies());
    assert!(s.select(0), "reply selectable immediately while lineTimer == 0.0");
    s.update(0.0);
    assert_eq!(s.mode.shown_line(), Some(7));

    // Case 2: if the worded reply becomes unavailable before lineTimer == 0.0 ticks, offer_shown
    // handles ReplyOffer::PassedOn(Some(6)) by advancing to line 7 instead of softlocking.
    let mut s = Stage::new(file(make_lines(), &[0]));
    s.book.returns.insert("show_worded", 1);
    s.begin();
    s.voice(None);
    s.update(1.0);
    s.skip();
    assert_eq!(s.mode.replies(), [Reply::Line(5)]);
    s.book.returns.insert("show_worded", 0);
    s.update(0.1);
    assert_eq!(
        s.mode.shown_line(),
        Some(7),
        "offer_shown advances through ReplyOffer::PassedOn instead of softlocking"
    );
}

/// `GameModeDialog::continueWaitsForClick` (+0x1B4) is written by `ShowResponses` (0x00690B70) from `OfferReplies`'s
/// `npc_line` NoVOIngame when offering a lone continue, and cleared when offering worded replies or for a line cut that
/// does not wait on its voice.
#[test]
fn continue_waits_for_click_follows_show_responses_not_shown_line() {
    let mut shown_no_vo = npc(10, &[1, 2]);
    shown_no_vo.no_vo_in_game = true;
    let lines = vec![Some(shown_no_vo), Some(reply(11, &[])), Some(reply(12, &[]))];
    let mut s = Stage::new(file(lines, &[0]));
    s.begin();
    assert!(
        !s.mode.continue_waits_for_click(false),
        "cleared by PlayLine's empty ShowResponses"
    );
    s.voice(None);
    s.update(1.0);
    assert_eq!(s.mode.replies(), [Reply::Line(1), Reply::Line(2)]);
    assert!(
        !s.mode.continue_waits_for_click(false),
        "worded replies keep continueWaitsForClick false even when shown_line has NoVOIngame"
    );
}

// ---- How a reply reads.

/// When a reply is offered, the dialogue mode shall show one with empty text as icon 0 and the continue text (empty
/// unless the continue waits for its click), and ask no icon label for it. [AddResponse 0x00690810: 0x00690860,
/// 0x00690AD3, 0x00690AFF, 0x00690B0E, 0x00690B10]
#[test]
fn an_empty_reply_shows_icon_0_and_the_continue_text() {
    // (case, its own icon, the continue text, what is shown)
    let cases = [
        ("an icon above 0 dropped", 5, CONTINUE, CONTINUE),
        ("an icon below 0 dropped", -3, CONTINUE, CONTINUE),
        ("the continue waiting for its click", 0, CONTINUE, CONTINUE),
        ("the continue not waiting: nothing", 0, "", ""),
    ];
    for (case, icon, continue_text, shown) in cases {
        let got = reply_text(
            String::new(),
            icon,
            |_| panic!("{case}: no label asked"),
            || continue_text.to_owned(),
        );
        assert_eq!(got, (shown.to_owned(), 0), "{case}");
    }
}

/// When a reply with text is offered, the dialogue mode shall show "(label) text" for an icon above 0, keeping the
/// icon, and its text alone, asking no label, for an icon of 0 or below. [AddResponse 0x00690810: 0x0069091B,
/// 0x0069092E.. 0x006909E6]
#[test]
fn a_worded_reply_brackets_its_icons_label_before_its_text() {
    // (case, the icon, its label, what is shown)
    let cases = [
        ("a label", 3, Some("Persuade"), "(Persuade) Why?"),
        ("an empty label", 1, Some(""), "() Why?"),
        ("no table: the label's fallback", 3, Some("???"), "(???) Why?"),
        ("StrRef 0: \"?\" and the name", 4, Some("?lie"), "(?lie) Why?"),
        ("icon 0: the text alone", 0, None, "Why?"),
        ("an icon below 0: the text alone", -2, None, "Why?"),
    ];
    for (case, icon, label, shown) in cases {
        let asked = RefCell::new(None);
        let got = reply_text(
            "Why?".to_owned(),
            icon,
            |i| {
                *asked.borrow_mut() = Some(i);
                label.map(str::to_owned)
            },
            || panic!("{case}: text asks for no continue"),
        );
        assert_eq!(got, (shown.to_owned(), icon), "{case}");
        assert_eq!(*asked.borrow(), (icon > 0).then_some(icon), "{case}: the label asked");
    }
}

/// When a reply's icon is labelled, the dialogue mode shall read "???" without table 202, the row's StrRef text where
/// it is not 0 (empty included), else "?" and the row's Name. [GetReplyIconLabel 0x0068CD80: 0x0068CDD8, 0x0068CDED,
/// 0x0068CDF7, 0x0068CE20, 0x0068CE6B]
#[test]
fn a_reply_icons_label_is_its_strrefs_text_or_its_name() {
    let text = |found: Option<&'static str>| move |_: u32| found.map(str::to_owned);
    // (case, the row: StrRef and Name, the StrRef's text, the label)
    let cases: [(&str, Option<(u32, Option<&str>)>, Option<&'static str>, &str); 6] = [
        ("no table", None, Some("x"), "???"),
        (
            "a StrRef's text",
            Some((7, Some("persuade"))),
            Some("Persuade"),
            "Persuade",
        ),
        (
            "a StrRef with no text: empty, not the name",
            Some((8, Some("lie"))),
            None,
            "",
        ),
        ("a StrRef with empty text", Some((8, Some("lie"))), Some(""), ""),
        (
            "StrRef 0: \"?\" and the name",
            Some((0, Some("lie"))),
            Some("x"),
            "?lie",
        ),
        ("a missing row: StrRef 0, an empty name", Some((0, None)), None, "?"),
    ];
    for (case, row, found, label) in cases {
        let row = row.map(|(strref, name)| (strref, name.map(str::to_owned)));
        let asks = row.as_ref().is_some_and(|(strref, _)| *strref != 0);
        let asked = std::cell::Cell::new(false);
        let got = reply_icon_label(row, |id| {
            asked.set(true);
            text(found)(id)
        });
        assert_eq!(got, label, "{case}");
        assert_eq!(asked.get(), asks, "{case}: the text asked only for a StrRef not 0");
    }
}

/// When Paragon draws a line's text itself, the conversation shall show it with the designer tags replaced in order and
/// the markup dropped, the words and brackets kept. [ReplaceDesignerTags 0x0051F110; inferred: the movie's htmlText
/// unstyled]
#[test]
fn a_line_drawn_by_paragon_shows_the_markup_taken() {
    let world = World::default();
    let tags = [
        ("<emp>", "<b>"),
        ("</emp>", "</b>"),
        ("<desc>", "<i>("),
        ("</desc>", ")</i>"),
    ]
    .map(|(a, b)| (a.to_owned(), b.to_owned()));
    // (case, the line, what is drawn)
    let cases = [
        (
            "tags replaced, markup dropped",
            "<desc>sighs</desc> I <emp>told</emp> you. <",
            "(sighs) I told you. <",
        ),
        ("no markup", "no markup", "no markup"),
    ];
    for (case, line, drawn) in cases {
        assert_eq!(plain_line(&tags, &world, line), drawn, "{case}");
    }
}

/// When Paragon draws a line's text itself, the conversation shall give the party's first, last, full and dog names for
/// their tags, and drop the tags where there is no party. [ExpandDesignerTag 0x0051D620: 0x0051D667; GetDogNameString
/// 0x0062ED50]
#[test]
fn a_line_drawn_by_paragon_gives_the_partys_names() {
    let mut world = World::default();
    let names = &mut world.party_state_mut().names;
    names.first = "Ana".to_owned();
    names.last = "Cousland".to_owned();
    names.dog = "Rex".to_owned();
    let line = "<FirstName/>|<LastName/>|<FullName/>|<DogName/>";
    assert_eq!(plain_line(&[], &world, line), "Ana|Cousland|Ana Cousland|Rex");
    let party = world.party();
    world.destroy(party);
    assert_eq!(plain_line(&[], &world, line), "|||", "no party: the tags dropped");
}

// ---- The voice.

/// When a line is voiced, the conversation shall name its event `<bank>/VO/<strref signed>` and its line `<strref
/// unsigned>`, with `_f` for a woman leader where that event exists, else `_m`. [BuildVoiceOverName 0x007F2B70:
/// 0x007F2BEF, 0x007F2C5E, 0x007F2CCC; ActionSpeakLine 0x007DC0D0]
#[test]
fn a_lines_voice_is_named_from_the_bank_and_the_strref() {
    // (case, bank, strref, leader female, the _f event exists, the event, the line)
    struct Case(&'static str, &'static str, u32, bool, bool, &'static str, &'static str);
    let cases = [
        Case(
            "a male leader",
            "bhm100_jowan",
            36451,
            false,
            true,
            "bhm100_jowan/VO/36451_m",
            "36451_m",
        ),
        Case(
            "a female leader, the event there",
            "vo_bank",
            123,
            true,
            true,
            "vo_bank/VO/123_f",
            "123_f",
        ),
        Case(
            "a female leader, no such event",
            "vo_bank",
            123,
            true,
            false,
            "vo_bank/VO/123_m",
            "123_m",
        ),
        Case(
            "no text: -1 and 4294967295",
            "b",
            u32::MAX,
            false,
            false,
            "b/VO/-1_m",
            "4294967295_m",
        ),
        Case(
            "no text, a female leader",
            "b",
            u32::MAX,
            true,
            true,
            "b/VO/-1_f",
            "4294967295_f",
        ),
        Case(
            "the high bit",
            "b",
            0x8000_0000,
            true,
            true,
            "b/VO/-2147483648_f",
            "2147483648_f",
        ),
        Case(
            "the high bit, male",
            "b",
            0x8000_0000,
            false,
            false,
            "b/VO/-2147483648_m",
            "2147483648_m",
        ),
        Case(
            "the largest signed",
            "b",
            0x7FFF_FFFF,
            false,
            false,
            "b/VO/2147483647_m",
            "2147483647_m",
        ),
    ];
    for Case(case, bank, strref, female, exists, event, line) in cases {
        let name = build_voice_over_name(bank, strref, female, |_| exists);
        assert_eq!(
            name,
            VoiceOverName {
                event: event.into(),
                line: line.into()
            },
            "{case}"
        );
    }
}

/// When a line's voice is named, the conversation shall ask only whether its `_f` event exists, and only for a female
/// leader; never the `_m` event. [BuildVoiceOverName 0x007F2B70: 0x007F2C2A, 0x007F2C5E]
#[test]
fn a_lines_voice_asks_only_for_the_female_event() {
    // (case, leader female, the _f event exists, the events asked)
    let cases: [(&str, bool, bool, &[&str]); 3] = [
        ("a female leader, found", true, true, &["b/VO/9_f"]),
        ("a female leader, missing", true, false, &["b/VO/9_f"]),
        ("a male leader", false, true, &[]),
    ];
    for (case, female, exists, events) in cases {
        let asked = RefCell::new(Vec::new());
        build_voice_over_name("b", 9, female, |event| {
            asked.borrow_mut().push(event.to_owned());
            exists
        });
        assert_eq!(*asked.borrow(), events, "{case}");
    }
}

/// When a line's voice is named, the conversation shall take the female voice where the party's leader is a woman,
/// never by the hero's or the speaker's gender; no leader object is male. [BuildVoiceOverName 0x007F2B70: +0x1E8 at
/// 0x007F2C06, 0x007F2C1F, 0x007F2C2A]
#[test]
fn a_lines_voice_follows_the_party_leaders_gender() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let leader = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
    let hero = world.hero();
    assert!(!voice_female(&world), "no leader object");
    world.party_state_mut().leader = leader;
    // (case, the leader's gender, the hero's, female voice)
    let cases = [
        ("a male leader", 1, 1, false),
        ("a male leader, a female hero", 1, FEMALE, false),
        ("a female leader, a male hero", FEMALE, 1, true),
    ];
    for (case, leader_gender, hero_gender, female) in cases {
        world.creature_data_mut(leader).identity.gender = leader_gender;
        if world.get(hero).is_some() {
            world.creature_data_mut(hero).identity.gender = hero_gender;
        }
        assert_eq!(voice_female(&world), female, "{case}");
    }
}

// ---- The close-up and the owner's turn.

/// When a no-cut line places its close-up, the dialogue mode shall stand the camera 0.9 m from a creature speaker's
/// eyes toward its partner swung 15°, the way taken as +x where it is under 1e-3 m. [PlaceDialogueCamera 0x0068D4B0:
/// 0x0068D543, 0x0068D584, 0x0068D629, 0x0068D641; Vector3::Normalized 0x00451A30]
#[test]
fn the_close_up_stands_along_the_way_to_the_partner() {
    // (case, facing, eyes, partner, the camera's x and y, and z where asked; tolerance 1e-4)
    struct Case(&'static str, Vec3, Option<Vec3>, Option<Vec3>, f32, f32, Option<f32>);

    let swing = 15f32.to_radians();
    let eyes = Some(Vec3::new(0.0, 0.0, 1.7));
    let facing_y = Vec3::new(0.0, 1.0, 0.0);
    let facing_x = Vec3::new(1.0, 0.0, 0.0);
    let along = |d: f32| (d * swing.cos(), d * swing.sin());
    let (x09, y09) = along(SHOT_DISTANCE);
    let (x9, y9) = along(9.0);
    let cases = [
        Case(
            "a partner 0.5 mm off: +x",
            facing_y,
            eyes,
            Some(Vec3::new(0.0005, 0.0, 0.0)),
            x09,
            y09,
            None,
        ),
        Case("no partner: along the facing", facing_x, eyes, None, x09, y09, None),
        Case(
            "no creature: 90 per cent of the way, 1 m up",
            facing_x,
            None,
            Some(Vec3::new(10.0, 0.0, 0.0)),
            x9,
            y9,
            Some(1.0),
        ),
    ];
    for Case(case, facing, eyes, partner, x, y, z) in cases {
        let (from, _) = dialogue_shot(Vec3::ZERO, facing, eyes, partner);
        assert!(
            (from.x - x).abs() < 1e-4 && (from.y - y).abs() < 1e-4,
            "{case}: {from:?}"
        );
        if let Some(z) = z {
            assert!((from.z - z).abs() < 1e-6, "{case}: {from:?}");
        }
    }
    // A partner 2 mm off in -y is over the threshold: made unit, the camera along -y.
    let (from, _) = dialogue_shot(Vec3::ZERO, facing_y, eyes, Some(Vec3::new(0.0, -0.002, 0.0)));
    assert!(from.y < 0.0);
}

/// When a dialogue begins, the dialogue mode shall immediately turn the owner toward the camera partner, to +x where
/// the two stand 1e-3 m apart or closer. [BeginConversation 0x006913E0: SetDesiredFacing at 0x006917D6;
/// Vector3::Normalized 0x00451A30: 0x00451A61]
#[test]
fn a_dialogue_turns_its_owner_to_the_partner() {
    // (case, the partner, the facing)
    let cases = [
        ("2 m along y", Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, 1.0, 0.0)),
        ("2 mm along x", Vec3::new(2e-3, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
        (
            "0.5 mm along y: +x",
            Vec3::new(0.0, 5e-4, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        ),
    ];
    for (case, partner, facing) in cases {
        let steps = entry_steps(false, Some(Vec3::ZERO), Some(partner));
        assert!(steps.contains(&EntryStep::Face(facing)), "{case}: {steps:?}");
    }
}
