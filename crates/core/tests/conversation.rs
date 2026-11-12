//! Contracts of the dialogue mode, through core's public API (the exe's address in each name).

mod common;
use paragon_core::World;
use paragon_core::script_commands::CLEAR_AMBIENT_DIALOGS;
use paragon_core::staging::{LINE_LEAD, LineTimer, cut_line_length, line_length};
use paragon_core::{Functions, GameMode};

/// GameModeDialog::Update 0x0068DDD0, the tail: a timer that is not below 0 (0x0068E1DD) runs down by the frame, and the replies
/// are offered once it is 0 or less (0x0068E1FD, `JP` not taken on equal): a line whose timer lands on exactly 0 is offered on
/// that frame, a frame of no seconds included. Each line's replies are offered once (0x0068E215 writes -1.0).
#[test]
fn game_mode_dialog_update_offers_when_the_timer_reaches_zero() {
    // A line with no voice: its timer is 0 after the lead (ShowLine 0x0068E250, 0x0068EC1F), offered at the first tail.
    let mut timer = LineTimer::default();
    timer.show(Some(0.0));
    assert!(!timer.offered());
    assert!(
        timer.tick(0.0),
        "a timer of exactly 0 offers, even on a frame of no seconds"
    );
    assert!(timer.offered());
    assert!(!timer.tick(0.5), "an offered line is not offered again");
    // A timer that runs down to exactly 0 offers then, not a frame later.
    let mut timer = LineTimer::default();
    timer.show(Some(1.0 + LINE_LEAD));
    assert!(!timer.tick(0.5));
    assert!(timer.tick(0.5));
}

/// GameModeDialog::Update 0x0068DDD0, the cut path: once the line's cut has finished (`IsFinished` 0x007CD290, 0x0068DE7B) and the
/// timer is not below 0 (0x0068DE8E), the replies are offered at once (0x0068DE9D), whatever the timer had left; the tail then
/// counts nothing (0x0068E1DD). Skip (0x0068DC10) offers the same way.
#[test]
fn game_mode_dialog_update_offers_when_the_line_cut_finishes() {
    let mut timer = LineTimer::default();
    timer.show(Some(cut_line_length(9.0, false, false)));
    assert!(!timer.tick(1.0), "the cut's timer runs on");
    assert!(
        timer.offer(),
        "the cut finished before its timer: offered on that frame"
    );
    assert!(timer.offered());
    assert!(!timer.offer(), "offered once");
    assert!(!timer.tick(10.0));
}

/// GameModeDialog::ShowLine 0x0068E250: a line's length less 0.3 (0x00C01810), none below 0 (0x0068EC1F). A forced (slideshow)
/// conversation's line (0x0068E485) and a no-cut line whose speaker object does not exist (0x0068E728) write no length: the lead
/// comes off what the timer held, so after an offer (-1.0) such a line is offered at the next tail, and a timer cut short by a
/// reply keeps its rest less the lead. The lengths: a cut's run time (0x0068E5F4), 1.0 where the cut plays until its voice
/// (0x0068E5CB) and the line is NoVOIngame (0x0068E5DB); with no cut, 1.0 for NoVOIngame (0x0068E944), else the voice's.
#[test]
fn game_mode_dialog_show_line_keeps_the_timer_for_a_slideshow_or_a_missing_speaker() {
    let mut timer = LineTimer::default();
    timer.show(Some(line_length(4.3, false)));
    assert!((timer.seconds() - 4.0).abs() < 1e-6);
    timer.show(None);
    assert!(
        (timer.seconds() - 3.7).abs() < 1e-6,
        "no length: the lead comes off what was left"
    );
    timer.offer();
    timer.show(None);
    assert_eq!(timer.seconds(), 0.0, "after an offer, none below 0");
    assert!(!timer.offered());
    assert!(timer.tick(0.016));
    // The constructor's 0 (0x00691011) for a slideshow's first line.
    let mut first = LineTimer::default();
    first.show(None);
    assert_eq!(first.seconds(), 0.0);
    // The lengths.
    assert_eq!(line_length(4.3, true), 1.0);
    assert_eq!(line_length(0.0, false), 0.0);
    assert_eq!(cut_line_length(9.3, true, true), 1.0);
    assert_eq!(cut_line_length(9.3, true, false), 9.3);
    assert_eq!(cut_line_length(9.3, false, true), 9.3);
}

/// GameMode::Update 0x00694640: `CCModule::Update` (the army's cooldowns) runs only where there is a module (0x006946AC) and the
/// mode's slot 0x50 answers true (0x006946B9): not while loading, nor on a full-screen screen or in the party picker, whose
/// updates never reach `GameMode::Update`.
#[test]
fn game_mode_update_runs_the_module_only_where_the_mode_allows() {
    let mut w = World::default();
    w.party_state.selection = vec![w.hero()];
    w.plot_actions.load_table([(1, 1)]);
    w.plot_actions.set_plot_action_cooldown(1, 10.0, 7, 0, 0, "");
    let left = |w: &World| w.plot_actions.cooldowns[&1].remaining;
    for mode in [GameMode::Loading, GameMode::Gui, GameMode::PartyPicker] {
        w.set_game_mode(mode, true);
        Functions::new(&mut w).update_module(1.0);
        assert_eq!(left(&w), 10.0, "{mode:?} does not update the module");
    }
    for mode in [GameMode::Explore, GameMode::Dialog, GameMode::Cutscene] {
        w.set_game_mode(mode, true);
        let before = left(&w);
        Functions::new(&mut w).update_module(1.0);
        assert_eq!(left(&w), before - 1.0, "{mode:?} updates the module");
    }
}

/// GameModeDialog::Leave 0x006910D0, AddKeptCreature 0x0068F820: the mode is made once (GameModeController::Initialize) and its kept
/// walkers are never cleared, so every conversation's leave answers every walker kept in any earlier one, once each.
#[test]
fn game_mode_dialog_leave_answers_every_walker_ever_kept() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Explore, true);
    w.set_game_mode(GameMode::Dialog, true);
    w.keep_out.around([0.0; 3], [4.0, 2.0, 0.0]);
    // A walker 3 m from the box's edge, walking in, is held and kept (KeepWalkerOutOfConversation 0x007A3B90); held again after its
    // state left 4 it is still one entry.
    assert!(
        w.keep_out
            .keep_walker_out_of_conversation(true, Some(0), 7, [-3.0, 1.0], [1.0, 0.0], 1.5)
    );
    assert!(
        w.keep_out
            .keep_walker_out_of_conversation(true, Some(0), 7, [-3.0, 1.0], [1.0, 0.0], 1.5)
    );
    w.leave_dialogue();
    assert_eq!(w.take_released_walkers(), [7]);
    // A later conversation keeps nobody, and its leave still answers the first one's walker.
    w.set_game_mode(GameMode::Dialog, true);
    w.keep_out.around([0.0; 3], [1.0; 3]);
    w.leave_dialogue();
    assert_eq!(w.take_released_walkers(), [7]);
}

/// 0x0068D641 (`PlaceDialogueCamera`, a creature speaker's direction to its partner through `Vector3::Normalized` 0x00451A30): a
/// direction whose squared length is under 1e-6 is the unit x, so the camera stands 0.9 m along +x, swung 15 degrees. The
/// other branches: 0x0068D543 no partner (0.9 m along the speaker's facing), 0x0068D584 and 0x0068D629 a speaker that is no
/// creature (its eyes (0, 0, 1), the way to its partner 90 per cent of it, not normalised). The rest (0x0068D4CE, 0x0068D4D8,
/// 0x0068D4EE, 0x0068D772, 0x0068D77B, 0x0068D785, 0x0068D7A1) are the host's guards.
#[test]
fn game_mode_dialog_place_dialogue_camera_takes_unit_x_for_a_degenerate_direction() {
    use paragon_core::staging::dialogue_shot;
    let swing = 15f32.to_radians();
    let eyes = Some([0.0, 0.0, 1.7]);
    // The partner 0.5 mm off in x: under the threshold, the unit x whatever its direction.
    let (from, _) = dialogue_shot([0.0; 3], [0.0, 1.0, 0.0], eyes, Some([0.0005, 0.0, 0.0]));
    assert!((from[0] - 0.9 * swing.cos()).abs() < 1e-5 && (from[1] - 0.9 * swing.sin()).abs() < 1e-5);
    // The partner 2 mm off in -y: over it, normalised, so the camera stands along -y.
    let (from, _) = dialogue_shot([0.0; 3], [0.0, 1.0, 0.0], eyes, Some([0.0, -0.002, 0.0]));
    assert!(from[1] < 0.0);
    // No partner: along the facing. No creature: 90 per cent of the way, from 1 m up.
    let (from, _) = dialogue_shot([0.0; 3], [1.0, 0.0, 0.0], eyes, None);
    assert!((from[0] - 0.9 * swing.cos()).abs() < 1e-5);
    let (from, _) = dialogue_shot([0.0; 3], [1.0, 0.0, 0.0], None, Some([10.0, 0.0, 0.0]));
    assert!((from[0] - 9.0 * swing.cos()).abs() < 1e-4 && (from[2] - 1.0).abs() < 1e-6);
}

/// 0x0069465D (`GameMode::Update`): the frame tail runs `LodManager::Update` only where the mode's slot 0x44 says so: the dialogue
/// mode's while no movie plays (0x00692200), the loading mode's never (its +0xC7, 0x006C58E0), every other mode's always
/// (0x004137C0). The jumps at 0x006946AC and 0x006946B9 are the module update's gates, the exe's other slot (0x50).
#[test]
fn game_mode_update_runs_the_lod_pass_where_the_mode_says() {
    assert!(GameMode::Explore.should_update_lod(false, false));
    assert!(GameMode::Combat.should_update_lod(true, false));
    assert!(GameMode::Cutscene.should_update_lod(false, false));
    assert!(GameMode::Dialog.should_update_lod(false, false));
    assert!(!GameMode::Dialog.should_update_lod(true, false));
    // The loading mode's is its own byte, off until a load step sets it.
    assert!(!GameMode::Loading.should_update_lod(false, false));
    assert!(GameMode::Loading.should_update_lod(false, true));
}

/// GameModeLoading::ShouldUpdateLod 0x006C58E0 (+0x14B): `Enter` clears it (0x006C5953); `Worker` (0x006C65C6),
/// `UpdateLightLoading` after `PlaceParty` (0x006C8650) and `AreaLoadSteps` (0x006C9199) set it. Only another enter clears it.
#[test]
fn game_mode_loading_should_update_lod_is_the_gate_a_load_step_sets() {
    let mut w = World::default();
    w.begin_loading(7);
    assert_eq!(w.interface.game_mode, GameMode::Loading);
    assert!(
        !w.should_update_lod(false),
        "the enter clears the gate: no LOD pass early in a load"
    );
    w.set_loading_lod();
    assert!(w.should_update_lod(false), "a load step has set it");
    w.set_game_mode(GameMode::Explore, true);
    assert!(w.should_update_lod(false), "every other mode's slot is true");
    w.begin_loading(2);
    assert!(!w.should_update_lod(false), "the next enter clears it again");
}

/// `Conversation::ResolveObjectTag` 0x007F2D80 (0x007F2F66, `cmp vector[index], ownerId`): a `HENCHMAN_<n>` tag naming the
/// conversation's own owner answers none (-1), and the member otherwise.
#[test]
fn resolve_object_tag_0x007f2d80_answers_none_for_the_owner_in_the_index_form() {
    let (mut w, area) = common::world();
    let hero = w.hero();
    w.get_mut(hero).unwrap().active = true;
    paragon_core::restore_follower_state(&mut w, hero, 1);
    let member = common::creature(&mut w, area, 0, [2.0, 0.0, 0.0]);
    paragon_core::restore_follower_state(&mut w, member, 1);
    let order = paragon_core::members_in_order(&w);
    let at = order
        .iter()
        .position(|&m| m == member)
        .expect("the member is in the party");
    let tag = format!("HENCHMAN_{at}");
    assert_eq!(
        paragon_core::conversation::resolve_object_tag(&w, &tag, hero, false),
        Some(member)
    );
    assert_eq!(
        paragon_core::conversation::resolve_object_tag(&w, &tag, member, false),
        None
    );
}

/// `GameModeDialog::BeginConversation` 0x006913E0 -> `Vector3::Normalized` 0x00451A30: the owner is turned to the partner, and with
/// the squared length of the way at 1e-6 or less (a partner 5e-4 m away) to `Normalized`'s (1, 0, 0), not left standing.
#[test]
fn begin_conversation_0x006913e0_faces_plus_x_on_the_partner() {
    use paragon_core::staging::{EntryStep, entry_steps};
    let steps = entry_steps(false, Some([0.0; 3]), Some([2e-3, 0.0, 0.0]));
    assert!(steps.contains(&EntryStep::Face([1.0, 0.0, 0.0])));
    let steps = entry_steps(false, Some([0.0; 3]), Some([0.0, 5e-4, 0.0]));
    assert!(steps.contains(&EntryStep::Face([1.0, 0.0, 0.0])));
    let steps = entry_steps(false, Some([0.0; 3]), Some([0.0, 2.0, 0.0]));
    assert!(steps.contains(&EntryStep::Face([0.0, 1.0, 0.0])));
}

/// `CAmbientDialogManager::Arm` 0x006FF190 (0x006FF36F): a speaker that is not a creature (a placeable) is answered true unarmed,
/// however near the hero.
#[test]
fn arm_0x006ff190_a_placeable_speaker_is_never_near() {
    use paragon_core::{ObjectType, World, conversation::near_hero};
    let mut world = World::default();
    let module = world.module();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "a", "a", module, [0.0; 3]);
    let creature = world.add(ObjectType::Creature, "c", "c", area, [1.0, 0.0, 0.0]);
    let placeable = world.add(ObjectType::Placeable, "p", "p", area, [1.0, 0.0, 0.0]);
    if let Some(h) = world.get_mut(hero) {
        h.area = area;
        h.position = [0.0; 3];
    }
    assert!(near_hero(&world, creature));
    assert!(!near_hero(&world, placeable));
}

/// `GameModeExplore::Leave` 0x00711480 (0x007114D1): leaving explore for the loading mode turns the tutorials off unless the load's
/// kind is 3; an area transition (kind 7) does.
#[test]
fn explore_leave_0x00711480_tutorials_off_for_a_load_but_kind_3() {
    use paragon_core::World;
    let mut world = World::default();
    world.interface.tutorials.enabled = true;
    world.begin_loading(7);
    assert!(!world.interface.tutorials.enabled);
}

/// `ScriptCommand::CLEARAMBIENTDIALOGS` (0x006510F0) asks the ambient manager's `Clear(id, id == -1, 1)` (0x006FF8E0) and answers
/// 1: a creature's barks, or every bark for OBJECT_INVALID (0x006FF997), each ended with its speaker's face fade cut
/// (`EndEntry`'s flag, 0x006FF0B0).
#[test]
fn clear_ambient_dialogs_0x006510f0_asks_the_managers_clear() {
    use paragon_core::Value::{Int, Object};
    use paragon_core::conversation::BarkClear;
    let (mut w, area) = common::world();
    let c = common::creature(&mut w, area, 0, [0.0; 3]);
    assert_eq!(common::call(&mut w, c, CLEAR_AMBIENT_DIALOGS, &[Object(c)]), [Int(1)]);
    assert_eq!(
        common::call(
            &mut w,
            c,
            CLEAR_AMBIENT_DIALOGS,
            &[Object(paragon_core::OBJECT_INVALID)]
        ),
        [Int(1)]
    );
    assert_eq!(
        w.bark_clears,
        [
            BarkClear::of(c, true),
            BarkClear {
                of: None,
                cancel_fade: true
            }
        ]
    );
}

/// `CAmbientDialogManager::Clear(id, all, flag)` (0x006FF8E0) takes every entry with `all` (0x006FF997), else the one keyed by the
/// id (0x006FF99F) and those whose conversation has it as a participant (0x006FF9B4).
#[test]
fn ambient_dialog_clear_0x006ff8e0_takes_the_ids_entries() {
    use paragon_core::conversation::BarkClear;
    let one = BarkClear::of(7, false);
    assert!(one.takes(7, &[]), "keyed by it");
    assert!(one.takes(3, &[3, 7]), "a participant of its conversation");
    assert!(!one.takes(3, &[3, 8]));
    let all = BarkClear::script(paragon_core::OBJECT_INVALID);
    assert!(all.takes(3, &[3]) && all.of.is_none());
}

/// An object's destructor (`CCObject::~CCObject` 0x0069A140) and a party creature taken out of its area
/// (`CCCreature::RemoveFromArea` 0x006B6E60) each end the creature's barks through `Clear(id, 0, 1)`.
#[test]
fn ccobject_destructor_0x0069a140_and_remove_from_area_0x006b6e60_end_the_barks() {
    use paragon_core::conversation::BarkClear;
    let (mut w, area) = common::world();
    let c = common::creature(&mut w, area, 0, [0.0; 3]);
    w.destroy(c);
    assert_eq!(w.bark_clears, [BarkClear::of(c, true)]);
    w.bark_clears.clear();
    let hero = w.hero();
    struct NoScripts;
    impl paragon_core::Scripts for NoScripts {
        fn load(&mut self, _: &str) -> Option<std::sync::Arc<paragon_core::Script>> {
            None
        }
    }
    paragon_core::controlled_exits_area(&mut w, &mut NoScripts, None);
    assert!(w.bark_clears.contains(&BarkClear::of(hero, true)));
}

/// `CCObject::FindNearestByTag` 0x006973B0 at 0x00697564: the tag asked is filtered (`FUN_004c3bc0`: alphanumerics and
/// underscores, at most 63) before it is compared with the objects' tags.
#[test]
fn find_nearest_by_tag_0x006973b0_filters_the_tag_asked() {
    use paragon_core::conversation::{filter_tag, find_nearest_by_tag};
    assert_eq!(filter_tag("gu-ard_1 !"), "guard_1");
    assert_eq!(filter_tag(&"a".repeat(70)).len(), 63);
    let (mut w, area) = common::world();
    let me = common::creature(&mut w, area, 0, [0.0; 3]);
    let found = w.add(
        paragon_core::ObjectType::Placeable,
        "guard_1",
        "guard",
        area,
        [3.0, 0.0, 0.0],
    );
    assert_eq!(find_nearest_by_tag(&w, me, "gu-ard_1 !", true), Some(found));
}
