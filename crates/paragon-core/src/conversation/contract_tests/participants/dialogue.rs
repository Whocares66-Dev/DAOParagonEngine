//! What the dialogue mode holds while it is on (`GameModeDialog`: who stands still, the module told of a speaker, the
//! end inside its leave, the owner's effects resumed) and its box that walkers are kept out of (+0x2D0..+0x2E4, the
//! kept walkers +0x2F0).

use super::*;
use crate::conversation::ambient::BarkClear;
use crate::conversation::cutscene::actor_list::stage_bounds;
use crate::conversation::keep_out::{KEPT_STATE, KEPT_TIMER, KeepOut};
use crate::conversation::participants::bind_object;
use crate::conversation::walk::abort_conversation;
use crate::math::{Quat, Vec2};

/// Fixture: EVENT_TYPE_CREATURE_ENTERS_DIALOGUE.
const ENTERS_DIALOGUE: i32 = crate::scripting::event_types::creature_enters_dialogue::KIND;

/// The stage of [`line_reply_line`] played to its end: line 0, the worded reply, line 2, its continue skipped.
fn played_through() -> Stage {
    let mut s = Stage::new(line_reply_line());
    s.begin();
    s.answer(0);
    s.skip_line();
    s
}

/// In a dialogue, the dialogue mode shall hold its owner, the party's leader and its line's speaker from their own
/// update until the mode is left. [IsParticipant 0x0068CC30; CCCreature::Update 0x006BE4B0: 0x006BE51C; PlayStartLine
/// 0x007F2370; PlayLine 0x007F1EF0; Leave 0x006910D0]
#[test]
fn a_dialogue_holds_its_owner_the_leader_and_the_speaker_until_it_is_left() {
    let mut s = Stage::new(line_reply_line());
    let hero = s.world.hero();
    s.begin();
    assert!(
        s.world.is_frozen(s.owner) && s.world.is_frozen(hero),
        "held from the first line"
    );
    s.answer(0);
    s.skip_line();
    assert_eq!(s.game_mode(), GameMode::Explore);
    assert!(
        !s.world.is_frozen(s.owner) && !s.world.is_frozen(s.world.hero()),
        "let go once the mode is left"
    );
}

/// When a dialogue shows its first line, the dialogue mode shall immediately activate its input group and show the
/// roofs; when it is left, it shall immediately take the group and give the roofs back. [BeginConversation 0x006913E0:
/// `Activate` at 0x00691716, `ShowRoofsForScene(false)`; Leave 0x006910D0: under the `began` byte,
/// `DeactivateDialogInputMode`, `ShowRoofsForScene(true)`]
#[test]
fn a_begun_dialogue_holds_its_input_group_and_shows_the_roofs_until_it_is_left() {
    use crate::game_modes::roof_fade::ShowRoofsForScene;
    use crate::input::{modes::Slot, tables::Group};
    let mut s = Stage::new(line_reply_line());
    s.begin();
    assert_eq!(
        s.world.input().modes.slot(Slot::GameMode),
        Some(Group::GameModeDialog.into())
    );
    assert_eq!(
        s.world.take_told::<ShowRoofsForScene>(),
        [ShowRoofsForScene { restore: false }]
    );
    s.answer(0);
    s.skip_line();
    assert_eq!(s.game_mode(), GameMode::Explore);
    assert_eq!(
        s.world.take_told::<ShowRoofsForScene>(),
        [ShowRoofsForScene { restore: true }]
    );
    assert_ne!(
        s.world.input().modes.slot(Slot::GameMode),
        Some(Group::GameModeDialog.into())
    );
}

/// When a line with no cut is shown, the dialogue mode shall immediately deliver event 86 to the module from the line's
/// speaker where the speaker is a creature. [ShowLine 0x0068E250; enters_dialogue over AIMaster::DeliverNow 0x0064AD80]
#[test]
fn the_module_hears_of_a_no_cut_lines_creature_speaker() {
    let mut s = Stage::new(line_reply_line());
    s.begin();
    let module = s.world.module();
    assert!(s.book.told.contains(&(module, ENTERS_DIALOGUE, s.owner)));
}

/// ShowLine (0x0068E250) delivers event 86 and reads RevertAnim when MakeLineCutscene fails.
#[test]
fn a_failed_line_cut_enters_dialogue_once_and_keeps_its_revert() {
    let mut lines = line_reply_line();
    let first = lines.lines[0].as_mut().unwrap();
    first.cutscene = true;
    first.revert_animation = true;
    let mut s = Stage::new(lines);
    s.begin();
    let event = (s.world.module(), ENTERS_DIALOGUE, s.owner);
    assert!(!s.book.told.contains(&event));
    s.with(|mode, _, talk| {
        mode.line_cut_failed(talk);
        mode.line_cut_failed(talk);
    });
    assert_eq!(s.book.told.iter().filter(|&&e| e == event).count(), 1);
    assert_eq!(s.journal().len(), 1);
    s.answer(0);
    assert_eq!(crate::animation::play::pause_plays_told(&s.world), [s.owner]);
}

/// When a line with no cut is shown, the dialogue mode shall immediately release and erase the last cut's actors that
/// are not its speaker or camera partner, so they stand still no more. [ShowLine 0x0068E250: 0x0068E3F1..0x0068E43F,
/// 0x0068E614..0x0068E654; RemoveMarkedParticipants 0x007F12E0, ReleaseAllParticipants 0x007F0870]
#[test]
fn a_line_without_a_cut_lets_go_the_last_cuts_actors() {
    let mut s = Stage::new(line_reply_line());
    let actor = s.creature("actor", Vec3::new(3.0, 0.0, 0.0));
    s.begin();
    let list = s.mode.conversation_mut().unwrap().participants_mut();
    bind_object(&mut s.world, &mut s.book, Some(list), actor);
    s.mode.conversation_mut().unwrap().participants_mut().mark(actor);
    assert!(s.world.is_frozen(actor), "fixture: a cut's actor");
    s.answer(0);
    assert_eq!(s.mode.shown_line(), Some(2));
    assert!(!s.world.is_frozen(actor));
    let listed = s.mode.conversation().unwrap().participants().ids();
    assert!(!listed.contains(&actor), "erased");
    assert!(listed.contains(&s.owner), "the speaker kept");
}

/// When a dialogue ends, the conversation shall run its end action once, before event 60, inside the mode's leave with
/// mode 4 current, its participants no longer in conversation and DialogIsAmbient 0. [Leave 0x006910D0, ~Conversation
/// 0x007F0F50: 0x007F0F80; HasParticipant 0x007F0930]
#[test]
fn the_end_action_runs_once_inside_the_modes_leave() {
    let mut s = played_through();
    let end = s.book.ran("end");
    assert_eq!(end.len(), 1);
    assert_eq!(
        (end[0].mode, end[0].owner_in_conversation, end[0].ambient),
        (GameMode::Dialog, false, false)
    );
    assert_eq!(s.game_mode(), GameMode::Explore);
    assert!(
        s.world.take_raised_now().iter().any(|(_, e)| e.kind == 60),
        "event 60 after the leave"
    );
}

/// When a dialogue is played, the journal shall immediately get one record, a line per shown line (its text strref) and
/// one per reply with text (its text strref, marked the player's). [Journal 0x006F4A40, 0x006F25E0, 0x006F26B0;
/// ShowLine 0x0068E250; TakeReply 0x0068D8F0]
#[test]
fn the_journal_holds_a_record_of_the_lines_shown_and_the_replies_chosen() {
    let s = played_through();
    assert_eq!(s.world.plots().journal.conversations.len(), 1, "one record");
    assert_eq!(
        s.journal().iter().map(|l| (l[1], l[2])).collect::<Vec<_>>(),
        [(10, 0), (11, 1), (12, 0)]
    );
}

/// When a conversation is aborted, the dialogue mode shall resume the effects of the mode's owner inside the call where
/// it is a creature (they are applied again and the holder told they changed), then hold no owner. [AbortConversation
/// 0x0068F470: +0x170 at 0x0068F4C9, GetCreatureById 0x005D58C0, JZ at 0x0068F4DD, ResumeEffects at 0x0068F4E1,
/// ResetConversationState at 0x0068F5EF; CCObject::ResumeEffects 0x006978F0: ApplyAllEffects at 0x006978FE, the
/// holder's slot 0x34 at 0x007A16C5]
#[test]
fn an_abort_resumes_the_owners_effects() {
    let (mut w, npc) = world_with(ObjectType::Creature, "npc", Vec3::ZERO);
    let door = w.add(ObjectType::Placeable, "d", "d", w.module(), Vec3::ZERO);
    // (case, the mode's owner, its effects resumed)
    for (case, owner, resumed) in [
        ("a creature", Some(npc), true),
        ("a placeable", Some(door), false),
        ("no object", Some(door + 1000), false),
        ("reset (-1)", None, false),
    ] {
        w.creature_mut(npc).unwrap().timers.effects_dirty = false;
        w.mode_states_mut().dialog.owner = owner;
        abort_conversation(&mut w, &mut Watch::default());
        assert_eq!(w.creature(npc).unwrap().timers.effects_dirty, resumed, "{case}");
        assert_eq!(w.mode_states().dialog.owner, None, "{case}: the owner reset");
    }
}

/// [`line_reply_line`] with its last line ambient, played to that line: the owner's dialogue become a bark at line 2
/// and the mode left. The install also holds "other" (line 0, text 20 -> reply 1, text 21 -> line 2, text 22), whose
/// end action is the script "end other".
fn bark_from_dialogue() -> Stage {
    let mut lines = line_reply_line();
    lines.lines[2].as_mut().unwrap().ambient = true;
    let mut s = Stage::new(lines);
    let other = ConversationFile {
        name: "other".into(),
        end: script("end other"),
        ..file(
            vec![Some(npc(20, &[1])), Some(reply(21, &[2])), Some(npc(22, &[]))],
            &[0],
        )
    };
    s.library.0.insert("other".into(), Arc::new(other));
    s.ask();
    s.take();
    s.voice(None);
    s.update(1.0);
    assert!(s.select(0));
    s.update(0.0);
    assert!(
        s.barks.entry(s.owner).is_some() && s.game_mode() == GameMode::Explore,
        "fixture: the dialogue a bark, the mode left"
    );
    s
}

/// While a dialogue that has shown a line is open, when a conversation that began as a dialogue and became a bark is
/// deleted, the dialogue mode shall immediately resume the open dialogue's owner's effects and mark itself finished,
/// and the open dialogue shall end at the next update, its end action run inside the mode's leave. A fault of the
/// exe's, kept (#530, #563). [LeaveDialogueMode 0x007EED70: EndConversation at 0x007EED8C leaves +0x34 set, tested at
/// 0x007EED97; ~Conversation 0x007F0F50: LeaveDialogueMode(false) at 0x007F10A7; AbortConversation 0x0068F470: +0x170
/// at 0x0068F4C9, ResumeEffects at 0x0068F4E1, MarkFinished at 0x0068F616; Leave 0x006910D0: +0x1C8 deleted at
/// 0x006912D0]
#[test]
fn a_bark_that_was_a_dialogue_ends_the_dialogue_open_at_its_end() {
    let mut s = bark_from_dialogue();
    let newer = s.creature("newer", Vec3::new(2.0, 0.0, 0.0));
    s.ask_of(newer, "other");
    s.take();
    assert_eq!(
        (s.game_mode(), s.mode.shown_line()),
        (GameMode::Dialog, Some(0)),
        "fixture: the newer dialogue shows its first line"
    );
    let old = s.owner;
    for id in [old, newer] {
        s.world.creature_mut(id).unwrap().timers.effects_dirty = false;
    }
    s.with(|_, barks, talk| barks.clear(talk, BarkClear::of(old, false)));
    assert_eq!(s.book.ran("end").len(), 1, "the bark's end action");
    assert!(
        s.world.creature(newer).unwrap().timers.effects_dirty,
        "the newer dialogue's owner resumed"
    );
    assert!(s.world.mode_states().dialog.finished, "the mode marked finished");
    s.take();
    assert_eq!(s.game_mode(), GameMode::Explore);
    assert_eq!(
        s.book.ran("end other").len(),
        1,
        "the newer dialogue's end action, in the leave"
    );
    assert!(!s.mode.holds_conversation());
}

/// When a dialogue's first shown line ends a bark that began as a dialogue (its speaker's barks cleared before the line
/// is shown), the dialogue shall go on: the abort finds no owner, the bark's handover having reset the mode's, and the
/// dialogue mode's begin clears the finished byte the abort set. [PlayLine 0x007F1EF0: Clear at 0x007F20DD before
/// BeginOnce 0x007EED30; EndConversation 0x0068F640: ResetConversationState at 0x0068F676; AbortConversation
/// 0x0068F470; BeginConversation 0x006913E0: 0x006914AF, 0x0069173C]
#[test]
fn a_bark_ended_by_a_dialogues_first_line_leaves_the_dialogue_on() {
    let mut s = bark_from_dialogue();
    let owner = s.owner;
    s.ask_of(owner, "other");
    s.take();
    assert_eq!(s.book.ran("end").len(), 1, "the bark ended by the line's clear");
    assert!(s.barks.entry(owner).is_none());
    assert_eq!(
        s.world.mode_states().dialog.owner,
        Some(owner),
        "the dialogue's begin made its owner the mode's"
    );
    assert_eq!(
        (
            s.game_mode(),
            s.mode.shown_line(),
            s.world.mode_states().dialog.finished
        ),
        (GameMode::Dialog, Some(0), false)
    );
    s.take();
    assert_eq!(s.game_mode(), GameMode::Dialog, "still open after the next update");
}

/// The box (0..10 in x and y) the walkers below walk toward, with nobody kept.
fn ten_box() -> KeepOut {
    KeepOut {
        min: Vec2::new(0.0, 0.0),
        max: Vec2::new(10.0, 10.0),
        kept: Default::default(),
    }
}

/// When a line is shown, the dialogue mode shall immediately box its speaker and camera partner a metre wider in x and
/// y, or take a line cut's stage bounds where the stage gives them. [ShowLine 0x0068E250: 0x0068EA0A..0x0068EA77,
/// GetStageBounds 0x007D2CA0 at 0x0068E5B9 into +0x2D0 and +0x2E0]
#[test]
fn a_line_boxes_its_speaker_and_partner_or_its_cuts_stage() {
    let mut keep = KeepOut::default();
    keep.around(Vec3::new(5.0, 1.0, 9.0), Vec3::new(3.0, 4.0, 0.0));
    assert_eq!(
        (keep.min, keep.max),
        (Vec2::new(2.0, 0.0), Vec2::new(6.0, 5.0)),
        "no cut"
    );
    keep.around(Vec3::new(3.0, -1.0, 5.0), Vec3::new(1.0, 2.0, 0.0));
    assert_eq!(
        (keep.min, keep.max),
        (Vec2::new(0.0, -2.0), Vec2::new(4.0, 3.0)),
        "no cut, z not boxed"
    );
    keep.from_stage(None);
    assert_eq!(
        (keep.min, keep.max),
        (Vec2::new(0.0, -2.0), Vec2::new(4.0, 3.0)),
        "a stage with none: as it was"
    );
    let at = Vec3::new(10.0, 0.0, 0.0);
    keep.from_stage(stage_bounds(
        &[Vec3::ZERO, Vec3::new(4.0, 2.0, 1.0)],
        at,
        Quat::IDENTITY,
    ));
    assert_eq!(
        (keep.min, keep.max),
        (Vec2::new(9.0, -1.0), Vec2::new(15.0, 3.0)),
        "a stage"
    );
    keep.from_stage(stage_bounds(&[Vec3::new(4.0, 2.0, 1.0)], at, Quat::IDENTITY));
    assert_eq!(
        (keep.min, keep.max),
        (Vec2::new(13.0, 1.0), Vec2::new(15.0, 3.0)),
        "a stage of one point"
    );
}

/// In the dialogue mode, if a walker outside the box would be two personal spaces ahead strictly inside it, then the
/// dialogue mode shall immediately hold the walker (state 4, timer 0x7FFFFFFF) and keep it.
/// [KeepWalkerOutOfConversation 0x007A3B90: 0x007A3BB0, 0x007A3BC3, 0x007A3BC9, 0x007A3BEF, 0x007A3C39, 0x007A3C49,
/// 0x007A3C52..0x007A3C67; IsPointInBounds 0x0068CCF0: TEST AH,0x41]
#[test]
fn a_walker_about_to_step_into_the_box_is_held() {
    // (case, the dialogue mode on, its movement state, where it stands, its direction, its personal space, held)
    type Row = (&'static str, bool, Option<i32>, (f32, f32), (f32, f32), f32, bool);
    let cases: [Row; 22] = [
        ("stepping in along x", true, Some(0), (-1.5, 5.0), (1.0, 0.0), 1.0, true),
        ("stepping in along y", true, Some(0), (5.0, -0.5), (0.0, 1.0), 1.0, true),
        (
            "stepping in near a corner",
            true,
            Some(0),
            (-0.5, 9.999),
            (1.0, 0.0),
            1.0,
            true,
        ),
        (
            "not in the dialogue mode",
            false,
            Some(0),
            (-1.5, 5.0),
            (1.0, 0.0),
            1.0,
            false,
        ),
        ("no movement record", true, None, (-1.5, 5.0), (1.0, 0.0), 1.0, false),
        (
            "held already (state 4)",
            true,
            Some(KEPT_STATE),
            (-1.5, 5.0),
            (1.0, 0.0),
            1.0,
            false,
        ),
        ("in state 2", true, Some(2), (-1.5, 5.0), (1.0, 0.0), 1.0, true),
        ("in state 3", true, Some(3), (-1.5, 5.0), (1.0, 0.0), 1.0, true),
        ("inside already", true, Some(0), (5.0, 5.0), (1.0, 0.0), 1.0, false),
        (
            "the point ahead short of the box",
            true,
            Some(0),
            (-5.0, 5.0),
            (1.0, 0.0),
            1.0,
            false,
        ),
        ("walking away", true, Some(0), (-1.0, 5.0), (-1.0, 0.0), 1.0, false),
        (
            "one space ahead outside, two inside",
            true,
            Some(0),
            (-1.5, 5.0),
            (1.0, 0.0),
            1.0,
            true,
        ),
        (
            "two spaces ahead still outside",
            true,
            Some(0),
            (-2.5, 5.0),
            (1.0, 0.0),
            1.0,
            false,
        ),
        (
            "a wider space reaches in",
            true,
            Some(0),
            (-2.5, 5.0),
            (1.0, 0.0),
            1.5,
            true,
        ),
        (
            "ahead on the left edge",
            true,
            Some(0),
            (-2.0, 5.0),
            (1.0, 0.0),
            1.0,
            false,
        ),
        (
            "standing on the left edge",
            true,
            Some(0),
            (0.0, 5.0),
            (1.0, 0.0),
            1.0,
            true,
        ),
        (
            "ahead on the top edge",
            true,
            Some(0),
            (5.0, 12.0),
            (0.0, -1.0),
            1.0,
            false,
        ),
        ("ahead on a corner", true, Some(0), (-2.0, -2.0), (1.0, 1.0), 1.0, false),
        (
            "ahead past the far x edge",
            true,
            Some(0),
            (-1.0, 5.0),
            (1.0, 0.0),
            6.0,
            false,
        ),
        (
            "ahead past the far y edge",
            true,
            Some(0),
            (5.0, -1.0),
            (0.0, 1.0),
            6.0,
            false,
        ),
        ("x not a number", true, Some(0), (f32::NAN, 5.0), (1.0, 0.0), 1.0, false),
        (
            "y not a number",
            true,
            Some(0),
            (-1.5, f32::NAN),
            (1.0, 0.0),
            1.0,
            false,
        ),
    ];
    for (case, dialogue, state, at, direction, space, held) in cases {
        let mut keep = ten_box();
        let at = Vec2::new(at.0, at.1);
        let direction = Vec2::new(direction.0, direction.1);
        let answer = keep.keep_walker_out_of_conversation(dialogue, state, 7, at, direction, space);
        assert_eq!(answer, held, "{case}");
        assert_eq!(keep.kept.contains(&7), held, "{case}: kept");
    }
    let mut empty = KeepOut::default();
    assert!(
        !empty.keep_walker_out_of_conversation(true, Some(0), 7, Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0), 1.0),
        "a box no line has set holds nobody"
    );
    let mut blocked = crate::ai::in_way::Blocked::Clear;
    blocked.keep();
    assert_eq!(
        (blocked.state(), blocked),
        (KEPT_STATE, crate::ai::in_way::Blocked::Waiting(KEPT_TIMER))
    );
    assert_eq!(KEPT_TIMER, 0x7FFF_FFFF);
}

/// When the dialogue mode is left, the dialogue mode shall immediately answer every walker any conversation has kept
/// since the game began, once each, for its wait to end, and empty its box. [Leave 0x006910D0, the loop over +0x2F4;
/// AddKeptCreature 0x0068F820; GameModeController::Initialize 0x00641A1B]
#[test]
fn leaving_the_dialogue_lets_go_every_walker_ever_kept() {
    let mut w = World::default();
    w.ask_and_take(GameMode::Explore, true);
    w.ask_and_take(GameMode::Dialog, true);
    w.conversation_state_mut()
        .keep_out
        .around(Vec3::ZERO, Vec3::new(4.0, 2.0, 0.0));
    let (at, toward) = (Vec2::new(-3.0, 1.0), Vec2::new(1.0, 0.0));
    for _ in 0..2 {
        assert!(
            w.conversation_state_mut()
                .keep_out
                .keep_walker_out_of_conversation(true, Some(0), 7, at, toward, 1.5)
        );
    }
    w.leave_dialogue();
    assert_eq!(w.take_released_walkers(), [7], "held twice, answered once");
    assert!(
        !w.conversation_state().keep_out.is_point_in_bounds(Vec2::new(1.0, 1.0)),
        "the box emptied"
    );
    w.ask_and_take(GameMode::Dialog, true);
    w.conversation_state_mut()
        .keep_out
        .around(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
    w.leave_dialogue();
    assert_eq!(
        w.take_released_walkers(),
        [7],
        "a later conversation's leave answers it too"
    );
}

/// ShowLine 0x0068E250 calls LookAt::Enable 0x006CAB00 once per ordinary line, even with the same pair.
#[test]
fn show_line_enables_both_heads_once_per_presentation() {
    let mut s = Stage::new(line_reply_line());
    let hero = s.world.hero();
    s.begin();
    for line in [0, 2] {
        if line == 2 {
            s.answer(0);
        }
        for (id, target) in [(hero, s.owner), (s.owner, hero)] {
            let writes = s.world.look_at_written(id).unwrap();
            assert_eq!(writes.switches(), [true]);
            assert_eq!(writes.conversation_targets().last(), Some(&Some(target)));
        }
        s.world.clear_look_at_writes();
        s.world.look_at(hero).unwrap().disable();
        s.update(0.0);
        assert_eq!(s.world.look_at_written(hero).unwrap().switches(), [false]);
        s.world.clear_look_at_writes();
    }
}

/// TakeReply 0x0068D8F0 calls Play(1, 1, -2, 1) at 0x0068D98C before advancing.
#[test]
fn taking_a_reply_reverts_the_speaker_in_core() {
    let mut lines = line_reply_line();
    lines.lines[0].as_mut().unwrap().revert_animation = true;
    let mut s = Stage::new(lines);
    s.begin();
    s.answer(0);
    assert_eq!(crate::animation::play::pause_plays_told(&s.world), [s.owner]);
}

/// `Update` (0x0068DDD0) fades the camera partner out on a line with no cut (`SetFade(0)` at 0x0068E0C2) and
/// `MarkFinished` (0x0068D810) back in (`SetFade(1)`): its stored fade (`CCObject::SetFade` 0x00695060).
#[test]
fn dialogue_updates_the_camera_partners_object_fade() {
    use crate::world::objects::scene::scene_alpha;
    let mut s = Stage::new(line_reply_line());
    let hero = s.world.hero();
    s.begin();
    s.update(0.0);
    assert_eq!(scene_alpha(&s.world, hero), 0.0);
    assert!(s.world.mark_dialogue_finished());
    assert_eq!(scene_alpha(&s.world, hero), 1.0);
}

/// `TakeReply` (0x0068D8F0) first stops the last line's speaker's voice, and `ShowLine` (0x0068E250) does again at its
/// head, each `StopVoice(true, cancelFade)` where that line had no cut; nothing else in the dialogue stops it.
#[test]
fn a_reply_and_the_next_line_each_stop_the_last_speakers_voice() {
    use crate::animation::play::StopVoice;
    let mut s = Stage::new(line_reply_line());
    s.begin();
    assert!(s.world.take_told::<StopVoice>().is_empty(), "no line before the first");
    s.answer(0);
    let stop = StopVoice {
        object: s.owner,
        cancel_fade: false,
    };
    assert_eq!(s.world.take_told::<StopVoice>(), [stop, stop]);
}
