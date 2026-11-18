//! A line's time, voice and replies in the dialogue mode (`GameModeDialog::ShowLine` 0x0068E250, `Update` 0x0068DDD0,
//! `HandleMessage_SkipDialogMessage` 0x0068DC10): the line's timer, the voice's length and end, the replies taken by
//! themselves, the lockout after a lone continue, the face reset a Skip leaves set, and event 86.

use super::*;
use crate::game_modes::staging::{
    CancelFade, LINE_LEAD, LineTimer, Lockout, NO_VOICE_SECONDS, SKIP_LOCKOUT, VoiceEnd, line_length, lone_reply,
    sends_enters_dialogue, skip_takes_reply, voice_end, voice_finished, voice_length,
};

/// Fixture: the tolerance of a timer's seconds after the lead is taken off in floats.
const SECONDS_TOLERANCE: f32 = 1e-6;

/// How a line is voiced.
#[derive(Clone, Copy, PartialEq)]
enum Voicing {
    Voiced,
    NoVoIngame,
}

/// When a line with no cut is shown, the dialogue mode's staging shall immediately set its timer to its voice length,
/// or 1 s if NoVOIngame, less 0.3 s and none below 0. [ShowLine 0x0068E250: 0x0068E944, 0x0068E959,
/// 0x0068EBFC..0x0068EC3D, the FCOM at 0x0068EC18; 0x00C01810, 0x00C01814]
#[test]
fn a_lines_timer_is_its_voice_less_the_lead() {
    struct Timed {
        case: &'static str,
        voice: f32,
        voicing: Voicing,
        left: f32,
    }
    use Voicing::{NoVoIngame, Voiced};
    #[rustfmt::skip]
    let cases = [
        Timed { case: "voiced", voice: 4.3, voicing: Voiced, left: 4.3 - LINE_LEAD },
        Timed { case: "NoVOIngame, whatever the voice", voice: 4.3, voicing: NoVoIngame, left: NO_VOICE_SECONDS - LINE_LEAD },
        Timed { case: "NoVOIngame, no voice", voice: 0.0, voicing: NoVoIngame, left: NO_VOICE_SECONDS - LINE_LEAD },
        Timed { case: "two seconds", voice: 2.0, voicing: Voiced, left: 2.0 - LINE_LEAD },
        Timed { case: "as long as the lead: 0", voice: LINE_LEAD, voicing: Voiced, left: 0.0 },
        Timed { case: "shorter than the lead: 0", voice: 0.1, voicing: Voiced, left: 0.0 },
        Timed { case: "no voice: 0", voice: 0.0, voicing: Voiced, left: 0.0 },
    ];
    for case in cases {
        let mut timer = LineTimer::default();
        timer.show(Some(line_length(case.voice, case.voicing == NoVoIngame)));
        assert!(
            (timer.seconds() - case.left).abs() < SECONDS_TOLERANCE,
            "{}: {}",
            case.case,
            timer.seconds()
        );
        assert!(!timer.offered(), "{}: no replies at once", case.case);
    }
}

/// When a line's voice length is asked, the dialogue mode's staging shall immediately take the speaker's face
/// animation's duration while one plays, else its sound's, else 0. [AnimBase::GetVoiceLength 0x00A5D4D0; ShowLine
/// 0x0068E250 at 0x0068E959]
#[test]
fn a_voices_length_is_the_faces_else_the_sounds() {
    struct Length {
        case: &'static str,
        face: Option<f32>,
        sound: Option<f32>,
        length: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Length { case: "the face's", face: Some(3.2), sound: Some(2.9), length: 3.2 },
        Length { case: "no face: the sound's", face: None, sound: Some(2.9), length: 2.9 },
        Length { case: "neither: 0", face: None, sound: None, length: 0.0 },
    ];
    for case in cases {
        assert_eq!(voice_length(case.face, case.sound), case.length, "{}", case.case);
    }
}

/// Whether a part of the voice still plays.
#[derive(Clone, Copy, PartialEq)]
enum Plays {
    Playing,
    Stopped,
}

/// When a line's voice is asked whether it has finished, the dialogue mode's staging shall immediately answer yes
/// exactly when neither the speaker's sound nor its face plays. [AnimBase::IsVoiceFinished 0x00A5D440; GameModeDialog::
/// Update 0x0068DDD0]
#[test]
fn a_voice_has_finished_when_neither_sound_nor_face_plays() {
    struct Ends {
        case: &'static str,
        sound: Plays,
        face: Plays,
        finished: Is,
    }
    use Plays::{Playing, Stopped};
    #[rustfmt::skip]
    let cases = [
        Ends { case: "neither plays", sound: Stopped, face: Stopped, finished: Is::Yes },
        Ends { case: "the sound still plays", sound: Playing, face: Stopped, finished: Is::No },
        Ends { case: "the face still plays", sound: Stopped, face: Playing, finished: Is::No },
        Ends { case: "both play", sound: Playing, face: Playing, finished: Is::No },
    ];
    for case in cases {
        let finished = voice_finished(case.sound == Playing, case.face == Playing);
        assert_eq!(finished, case.finished.yes(), "{}", case.case);
    }
}

/// The first reply offered.
#[derive(Clone, Copy, PartialEq)]
enum First {
    Empty,
    WithText,
}

/// A replies case: how many are offered, the first, and whether one is taken.
struct Taken {
    case: &'static str,
    offered: usize,
    first: First,
    taken: Is,
}

/// When a line's replies are offered, the dialogue mode's staging shall take one by itself exactly when one reply is
/// offered and it is the empty continue. [GameModeDialog::Update 0x0068DDD0]
#[test]
fn a_lone_empty_reply_is_taken_by_itself() {
    use First::{Empty, WithText};
    #[rustfmt::skip]
    let cases = [
        Taken { case: "one empty", offered: 1, first: Empty, taken: Is::Yes },
        Taken { case: "one with text", offered: 1, first: WithText, taken: Is::No },
        Taken { case: "two, the first empty", offered: 2, first: Empty, taken: Is::No },
        Taken { case: "none", offered: 0, first: Empty, taken: Is::No },
    ];
    for case in cases {
        assert_eq!(
            lone_reply(case.offered, case.first == Empty),
            case.taken.yes(),
            "{}",
            case.case
        );
    }
}

/// When the player skips with replies offered, the dialogue mode's staging shall immediately take the first reply
/// exactly when it is empty, with no lockout. [HandleMessage_SkipDialogMessage 0x0068DC10 at 0x0068DD20; TakeReply
/// 0x0068D8F0]
#[test]
fn a_skip_takes_the_first_reply_when_it_is_empty() {
    use First::{Empty, WithText};
    #[rustfmt::skip]
    let cases = [
        Taken { case: "one empty", offered: 1, first: Empty, taken: Is::Yes },
        Taken { case: "three, the first empty", offered: 3, first: Empty, taken: Is::Yes },
        Taken { case: "none", offered: 0, first: Empty, taken: Is::No },
        Taken { case: "two, the first with text", offered: 2, first: WithText, taken: Is::No },
    ];
    for case in cases {
        assert_eq!(
            skip_takes_reply(case.offered, case.first == Empty),
            case.taken.yes(),
            "{}",
            case.case
        );
    }
}

/// The replies a line ends with.
#[derive(Clone, Copy, PartialEq)]
enum Replies {
    LoneContinue,
    Others,
}

/// The speaker's voice.
#[derive(Clone, Copy, PartialEq)]
enum Voice {
    Ended,
    StillPlaying,
    Absent,
}

/// In a line with no cut, when the speaker's voice ends, the dialogue mode's staging shall immediately take a lone
/// continue, or tell the movie for other replies; a speaker with no voice gets neither. [GameModeDialog::Update
/// 0x0068DDD0: 0x0068E05A..0x0068E065; InvokeConversationOnNPCLineFinished 0x0068CC60]
#[test]
fn a_voices_end_takes_the_lone_continue_or_tells_the_movie() {
    struct End {
        case: &'static str,
        replies: Replies,
        voice: Voice,
        end: VoiceEnd,
    }
    use Replies::{LoneContinue, Others};
    use Voice::{Absent, Ended, StillPlaying};
    #[rustfmt::skip]
    let cases = [
        End { case: "a lone continue, the voice ended", replies: LoneContinue, voice: Ended, end: VoiceEnd::TakeContinue },
        End { case: "other replies, the voice ended", replies: Others, voice: Ended, end: VoiceEnd::TellMovie },
        End { case: "the voice still playing", replies: LoneContinue, voice: StillPlaying, end: VoiceEnd::Nothing },
        End { case: "no voice, a lone continue", replies: LoneContinue, voice: Absent, end: VoiceEnd::Nothing },
        End { case: "no voice, other replies", replies: Others, voice: Absent, end: VoiceEnd::Nothing },
    ];
    for case in cases {
        let (has_voice, finished) = (case.voice != Absent, case.voice != StillPlaying);
        let got = voice_end(case.replies == LoneContinue, has_voice, finished);
        assert_eq!(got, case.end, "{}", case.case);
    }
}

/// After the dialogue mode's staging takes a lone continue by itself, it shall ignore Skip for 1000 ms of frames, the
/// lockout losing each frame's seconds exactly. [GameModeDialog::Update 0x0068DDD0: 0x0068DE2E, 0x0068DEA4, 0x0068DF4A;
/// HandleMessage_SkipDialogMessage 0x0068DC10 at 0x0068DC3A]
#[test]
fn skip_is_ignored_for_a_second_after_a_lone_continue() {
    struct Locked {
        case: &'static str,
        frames: &'static [f32],
        ignored: &'static [Is],
        left: f32,
    }
    use Is::{No, Yes};
    #[rustfmt::skip]
    let cases = [
        Locked { case: "two frames of 0.6 s", frames: &[0.6, 0.6], ignored: &[Yes, No], left: SKIP_LOCKOUT - 1.2 },
        Locked { case: "0.25 s then 0.75 s: 0 left is not ignored", frames: &[0.25, 0.75], ignored: &[Yes, No], left: 0.0 },
        Locked { case: "it runs on below 0", frames: &[0.25, 0.75, 0.5], ignored: &[Yes, No, No], left: -0.5 },
    ];
    for case in cases {
        let mut lockout = Lockout::default();
        assert!(!lockout.locked(), "{}: none before", case.case);
        lockout.start();
        assert!(lockout.locked(), "{}: at once", case.case);
        for (dt, ignored) in case.frames.iter().zip(case.ignored) {
            lockout.tick(*dt);
            assert_eq!(lockout.locked(), ignored.yes(), "{}", case.case);
        }
        assert!(
            (lockout.left() - case.left).abs() < SECONDS_TOLERANCE,
            "{}: {}",
            case.case,
            lockout.left()
        );
    }
}

/// What a case does to the face reset.
#[derive(Clone, Copy)]
enum Step {
    Skip,
    SkipTookNothing,
    Enter,
}

/// After a Skip that is not ignored, the dialogue mode's staging shall reset each voice it stops at once until a Skip
/// that takes nothing or a new conversation. [HandleMessage_SkipDialogMessage 0x0068DC10: 0x0068DC67, 0x0068DDA3;
/// GameModeDialog::Enter 0x0068FE40 at 0x0068FE70; StopVoice 0x00A5D360]
#[test]
fn a_skip_resets_the_faces_until_a_skip_that_takes_nothing_or_a_new_conversation() {
    struct Reset {
        case: &'static str,
        steps: &'static [Step],
        resets: &'static [Is],
    }
    use Is::{No, Yes};
    use Step::{Enter, Skip, SkipTookNothing};
    #[rustfmt::skip]
    let cases = [
        Reset { case: "a skip: every stop after", steps: &[Skip], resets: &[Yes] },
        Reset { case: "then a skip that takes nothing", steps: &[Skip, SkipTookNothing], resets: &[Yes, No] },
        Reset { case: "a new conversation clears it", steps: &[Skip, Enter], resets: &[Yes, No] },
        Reset { case: "an enter with it clear leaves it clear", steps: &[Enter, Enter], resets: &[No, No] },
    ];
    for case in cases {
        let mut flag = CancelFade::default();
        assert!(!flag.resets_face(), "{}: none at first", case.case);
        for (step, resets) in case.steps.iter().zip(case.resets) {
            match step {
                Skip => flag.skip(),
                SkipTookNothing => flag.skip_took_nothing(),
                Enter => flag.enter(),
            }
            assert_eq!(flag.resets_face(), resets.yes(), "{}", case.case);
            assert_eq!(flag.resets_face(), resets.yes(), "{}: for the next stop too", case.case);
        }
    }
}

/// When a line starts, the dialogue mode's staging shall immediately send CREATURE_ENTERS_DIALOGUE (86) exactly when the
/// line has no cut and its speaker is a creature. [ShowLine 0x0068E250, the no-cut branch; AIMaster::DeliverNow]
#[test]
fn a_no_cut_line_of_a_creature_sends_event_86() {
    /// The line's cut.
    #[derive(Clone, Copy, PartialEq)]
    enum Cut {
        NoCut,
        ACut,
    }
    /// The line's speaker.
    #[derive(Clone, Copy, PartialEq)]
    enum Speaker {
        Creature,
        NoCreature,
    }
    struct Sent {
        case: &'static str,
        cut: Cut,
        speaker: Speaker,
        sent: Is,
    }
    #[rustfmt::skip]
    let cases = [
        Sent { case: "no cut, a creature", cut: Cut::NoCut, speaker: Speaker::Creature, sent: Is::Yes },
        Sent { case: "a cut", cut: Cut::ACut, speaker: Speaker::Creature, sent: Is::No },
        Sent { case: "no creature", cut: Cut::NoCut, speaker: Speaker::NoCreature, sent: Is::No },
    ];
    for case in cases {
        let got = sends_enters_dialogue(case.cut == Cut::ACut, case.speaker == Speaker::Creature);
        assert_eq!(got, case.sent.yes(), "{}", case.case);
    }
}
