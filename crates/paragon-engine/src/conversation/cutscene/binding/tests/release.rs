use super::super::bind::suspend_area;
use super::*;

/// An interrupted line cut stops the face and its attached voice. A played-through cut
/// releases the face but allows that same voice to finish (0x007D9760).
#[test]
fn line_cut_teardown_stops_its_own_face_even_in_the_conversation_slot() {
    use crate::audio::{Hush, VoiceSlot};
    use crate::creature::face::{FacePlay, attach_line_face};
    let Some(install) = crate::test_support::install() else {
        return;
    };
    for played_through in [false, true] {
        let mut ecs = World::new();
        ecs.init_resource::<Messages<Hush>>();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let (mut playing, bound) = bound_cut(&mut ecs, &mut world, area, &[ObjectType::Creature], Some(a_line()));
        let actor = bound[0].0;
        attach_line_face(&mut ecs, actor, &install);
        playing.cut.actors[0]
            .actions
            .push(action_of(crate::conversation::cutscene::SPEAK_LINE));
        if played_through {
            playing.player.skip(); // The fixture's runtime is zero.
        }
        assert_eq!(playing.player.played_through(), played_through);
        release_now(&mut ecs, playing, &mut world, None);
        assert!(ecs.get::<FacePlay>(actor).is_none());
        let stopped = ecs
            .resource::<Messages<Hush>>()
            .iter_current_update_messages()
            .any(|h| h.0 == VoiceSlot::Conversation);
        assert_eq!(stopped, !played_through);
    }
}

#[test]
fn skipping_a_line_to_the_end_releases_its_voice_even_without_a_face() {
    use crate::audio::{Hush, VoiceSlot};
    for voiced in [None, Some(36454)] {
        let mut ecs = World::new();
        ecs.init_resource::<Messages<Hush>>();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let (mut playing, _) = bound_cut(&mut ecs, &mut world, area, &[ObjectType::Creature], Some(a_line()));
        playing.cut.actors[0]
            .actions
            .push(action_of(crate::conversation::cutscene::SPEAK_LINE));
        playing.voiced = voiced;
        playing.player.skip_to_end();
        release_now(&mut ecs, playing, &mut world, None);
        let stops: Vec<_> = ecs
            .resource::<Messages<Hush>>()
            .iter_current_update_messages()
            .map(|h| h.0)
            .collect();
        assert_eq!(stops, voiced.map(|_| VoiceSlot::Conversation).as_slice());
    }
}

/// The teardown (0x007E10A0; DAOLib dev/CUTSCENES.md, 172313c): a line cut's creature whose own place and
/// facing still equal those at binding goes to its FinalPos on the stage; one a script moved during the cut
/// stays where the script put it (#218, Teagan's jump to the mill). A script cut's go back to their bind place
/// either way (put back 1, 0x007E1381 to 0x007E1513).
#[test]
fn a_line_cut_leaves_a_creature_a_script_moved() {
    /// Fixture: where a script's SetPosition put the first creature during the cut (UT_LocalJump).
    const JUMPED: Vec3 = Vec3::new(350.0, 332.0, 37.0);
    let release_with = |line: Option<LineKey>| {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let (playing, bound) = bound_cut(&mut ecs, &mut world, area, &[ObjectType::Creature; 2], line);
        world.place_mut(bound[0].1).unwrap().position = JUMPED.core();
        release_now(&mut ecs, playing, &mut world, None);
        let placed = |&(e, o): &(Entity, u32)| {
            (
                ecs.get::<Transform>(e).unwrap().translation,
                world.place(o).unwrap().position,
            )
        };
        bound.iter().map(placed).collect::<Vec<_>>()
    };
    let line = release_with(Some(a_line()));
    assert_eq!(line[0], (JUMPED, JUMPED.core()));
    assert_eq!(line[1], (FINAL_AT, FINAL_AT.core()));
    let script = release_with(None);
    assert_eq!(script[0].0, BOUND_AT);
    assert_eq!(script[1].0, BOUND_AT);
}

/// `~Conversation` (0x007F0F50) releases its participants, then `LeaveDialogueMode(0)` (0x007EED70) calls
/// `GameModeDialog::AbortConversation` (0x0068F470), which deletes the dialogue mode's line cut in the same call: the
/// cut is no longer held, and a creature the conversation has just released, standing as the cut's bind recorded it,
/// is at its stage end place before any creature update (#606: Redcliffe's arrival talk). A script's cut is not the
/// dialogue's, and the conversation's end leaves it held.
#[test]
fn a_line_cut_goes_with_its_conversation_in_the_same_call() {
    let run = |line: Option<LineKey>| {
        let mut ecs = World::new();
        paragon_core::world::World::install(&mut ecs);
        let creature = {
            let rules = paragon_core::world::World::from_ecs_mut(&mut ecs);
            let area = area_of(rules, "area");
            rules.add(ObjectType::Creature, "o0", "o0", area, BOUND_AT.core())
        };
        let entity = ecs.spawn(Transform::from_translation(BOUND_AT)).id();
        let actor = Actor {
            final_position: FINAL_AT.to_array(),
            final_orientation: IDENTITY_TURN,
            ..blank_actor()
        };
        let mut playing = Playing::new("t".into(), cut_of(0.0, vec![actor]), (Vec3::ZERO, Quat::IDENTITY), line);
        playing.actors[0].bind_drawing(entity, creature, Transform::from_translation(BOUND_AT));
        record_bind(
            &mut playing.player,
            &playing.cut.actors[0],
            creature,
            paragon_core::world::World::from_ecs(&ecs),
        );
        ecs.insert_resource(crate::conversation::cutscene::Cutscenes {
            playing: Some(playing),
            ..Default::default()
        });
        crate::conversation::cutscene::loading::let_go_line_with_conversation(&mut ecs);
        let held = ecs
            .resource::<crate::conversation::cutscene::Cutscenes>()
            .playing
            .is_some();
        let placed = paragon_core::world::World::from_ecs(&ecs)
            .place(creature)
            .unwrap()
            .position;
        (held, placed, ecs.get::<Transform>(entity).unwrap().translation)
    };
    assert_eq!(
        run(Some(a_line())),
        (false, FINAL_AT.core(), FINAL_AT),
        "let go at once, the creature at its stage end place"
    );
    assert_eq!(
        run(None),
        (true, BOUND_AT.core(), BOUND_AT),
        "a script's cut stays held"
    );
}

/// Fixture: where each object of [`bound_cut`] stood when bound.
pub(super) const BOUND_AT: Vec3 = Vec3::new(1.0, 2.0, 0.0);
/// Fixture: each actor's FinalPos in [`bound_cut`], on an identity stage.
pub(super) const FINAL_AT: Vec3 = Vec3::new(10.0, 0.0, 0.0);

/// `CutscenePlayer::Teardown` (0x007E10A0): only a creature set at its stage end place is reattached
/// (`CCCreature::ReattachAreasOfEffect` 0x006B3070, CALL at 0x007E14FC, in the branch from 0x007E1402), but every
/// branch sets the place through `CCObject::SetPosition(p, true)` (0x00695540: at the stage end place, where a
/// script left it, 0x007E1503, and where it was bound, 0x007E1513), whose `OnPositionChanged` (0x00697AE0, through
/// the creature's 0x006B5EF0) moves its linked areas of effect to it first (`MoveLinkedObjects` 0x006969F0): in
/// each case the area of effect stands where its owner is set.
#[test]
fn teardown_0x007e10a0_moves_linked_areas_of_effect_with_every_place_set() {
    /// Fixture: a living creature's health.
    const HEALTH: f32 = 10.0;
    const CURRENT: paragon_core::world::properties::PropertyValue =
        paragon_core::world::properties::PropertyValue::Current;
    let run = |line: Option<LineKey>, moved: bool| {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let (playing, bound) = bound_cut(&mut ecs, &mut world, area, &[ObjectType::Creature], line);
        let creature = bound[0].1;
        world.store_property(creature, paragon_core::game::combat::HEALTH, CURRENT, HEALTH);
        let aoe = world.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO.core());
        world.insert_part(
            aoe,
            paragon_core::game::combat::aoe::AoeData {
                shape: b'S',
                radius: 3.0,
                owner: creature,
                ..Default::default()
            },
        );
        if moved {
            world.place_mut(creature).unwrap().position = Vec3::new(30.0, 0.0, 0.0).core();
        }
        release_now(&mut ecs, playing, &mut world, None);
        (
            world.place(creature).unwrap().position,
            world.place(aoe).unwrap().position,
        )
    };
    assert_eq!(
        run(Some(a_line()), false),
        (FINAL_AT.core(), FINAL_AT.core()),
        "stage place"
    );
    assert_eq!(
        run(Some(a_line()), true),
        (Vec3::new(30.0, 0.0, 0.0).core(), Vec3::new(30.0, 0.0, 0.0).core()),
        "moved by a script"
    );
    assert_eq!(run(None, false), (BOUND_AT.core(), BOUND_AT.core()), "put back");
}

/// 0x007E1381/0x007E138B: a placeable in a line's cut goes back to where it was bound (0x007E1513), not to its
/// FinalPos as an unmoved creature does; an object neither creature nor placeable is passed by (0x007E1359), left
/// where it is drawn.
#[test]
fn teardown_0x007e10a0_puts_a_placeable_back_and_passes_other_objects_by() {
    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let kinds = [ObjectType::Placeable, ObjectType::Creature, ObjectType::Waypoint];
    let (playing, bound) = bound_cut(&mut ecs, &mut world, area, &kinds, Some(a_line()));
    let drawn = Vec3::new(5.0, 5.0, 0.0);
    ecs.entity_mut(bound[2].0).insert(Transform::from_translation(drawn));
    release_now(&mut ecs, playing, &mut world, None);
    let at = |i: usize| ecs.get::<Transform>(bound[i].0).unwrap().translation;
    assert_eq!(at(0), BOUND_AT, "placeable");
    assert_eq!(at(1), FINAL_AT, "creature");
    assert_eq!(at(2), drawn, "waypoint");
}

/// 0x007E1336: each bound object takes its automatic showing back (+0x23D = 1), wherever it stands, not only those
/// of the area the teardown resumes.
#[test]
fn teardown_0x007e10a0_gives_each_bound_object_its_automatic_showing_back() {
    let mut ecs = World::new();
    let (mut world, _, elsewhere) = staged_areas();
    let (playing, bound) = bound_cut(&mut ecs, &mut world, elsewhere, &[ObjectType::Creature], None);
    world.model_state_mut(bound[0].1).unwrap().shown_automatic = false;
    release_now(&mut ecs, playing, &mut world, None);
    assert!(world.model_state(bound[0].1).unwrap().shown_automatic);
}

/// 0x007E1784: after the bound objects the player's area is resumed (`CCArea::ResumeAfterCutscene` 0x0067CAD0): an
/// object of it that the cut never bound is shown and takes its automatic showing back; another area's is not
/// touched.
#[test]
fn teardown_0x007e10a0_resumes_the_current_area() {
    let mut ecs = World::new();
    let (mut world, area, elsewhere) = staged_areas();
    let here = world.add(ObjectType::Creature, "here", "here", area, Vec3::ZERO.core());
    let away = world.add(ObjectType::Creature, "away", "away", elsewhere, Vec3::ZERO.core());
    for o in [here, away] {
        let m = world.model_state_mut(o).unwrap();
        m.shown_in_room = false;
        m.shown_automatic = false;
    }
    woken(&mut world);
    let playing = play(blank_cut());
    release_now(&mut ecs, playing, &mut world, None);
    let x = world.model_state(here).unwrap();
    assert!(x.shown_in_room && x.shown_automatic);
    assert!(woken(&mut world).contains(&here));
    let y = world.model_state(away).unwrap();
    assert!(!y.shown_in_room && !y.shown_automatic);
}

/// 0x007E170B: each placed object is unbound (`UnbindObject` 0x007CF3D0); in a line's cut that marks its creature
/// for removal from the conversation's participants, and leaves one the cut did not bind unmarked.
#[test]
fn teardown_0x007e10a0_unbinds_a_line_cuts_creatures() {
    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let (playing, bound) = bound_cut(
        &mut ecs,
        &mut world,
        area,
        &[ObjectType::Creature, ObjectType::Creature],
        Some(a_line()),
    );
    let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO.core());
    let mut participants = Participants::default();
    for o in [bound[0].1, bound[1].1, other] {
        participants.add_participant(o, None);
    }
    release_now(&mut ecs, playing, &mut world, Some(&mut participants));
    assert_eq!(participants.remove_marked().1, vec![bound[0].1, bound[1].1]);
}

/// 0x007E1402: a creature not put back that still stands as bound goes to its stage end place whether or not a
/// track of the cut ever placed its actor: the record's FinalPos (+0x1C) is read with no such test.
#[test]
fn teardown_0x007e10a0_sends_an_unmoved_creature_no_track_placed_to_its_stage_end_place() {
    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let (mut playing, bound) = bound_cut(&mut ecs, &mut world, area, &[ObjectType::Creature], Some(a_line()));
    playing.actors[0].position = None;
    release_now(&mut ecs, playing, &mut world, None);
    assert_eq!(ecs.get::<Transform>(bound[0].0).unwrap().translation, FINAL_AT);
    assert_eq!(world.place(bound[0].1).unwrap().position, FINAL_AT.core());
}

/// 0x007E142D..0x007E14CA: the stage end place is the stage's place plus FinalPos turned by the stage's
/// orientation, and the creature faces the way the stage turns FinalOri's forward axis: on a stage a quarter turn
/// about z, FinalPos (10, 0, 0) lies along the world's y and the facing is the quarter turn.
#[test]
fn teardown_0x007e10a0_places_a_creature_on_a_turned_stage() {
    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let stage_at = Vec3::new(100.0, 0.0, 0.0);
    let (playing, bound) = bound_cut_on(
        &mut ecs,
        &mut world,
        area,
        &[ObjectType::Creature],
        Some(a_line()),
        (stage_at, Quat::from_rotation_z(90f32.to_radians())),
    );
    release_now(&mut ecs, playing, &mut world, None);
    let drawn = ecs.get::<Transform>(bound[0].0).unwrap();
    assert!(drawn.translation.distance(stage_at + Vec3::Y * FINAL_AT.x) < 1e-4);
    assert!((drawn.rotation * Vec3::Y).distance(Vec3::NEG_X) < 1e-4);
    assert!((world.place(bound[0].1).unwrap().facing() - 90.0).abs() < 1e-3);
}

/// 0x007E1124 and 0x007E11B1: every actor is reset (`Actor::Reset` 0x007D8920: a bound creature's look-at told, one
/// that is no participant of a conversation here) and destroyed (`~Actor` 0x007E04E0: a figure of the cut's own is
/// gone); the creature is no longer the cut's (the player's state 7, 0x007E10E3: `release` takes the cut whole).
#[test]
fn teardown_0x007e10a0_resets_each_actor_and_removes_the_cuts_own_figures() {
    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let (mut playing, bound) = bound_cut(
        &mut ecs,
        &mut world,
        area,
        &[ObjectType::Creature, ObjectType::Creature],
        None,
    );
    playing.actors[1].object = None;
    playing.actors[1].figure = true;
    ecs.entity_mut(bound[0].0).insert(Acting);
    release_now(&mut ecs, playing, &mut world, None);
    assert!(ecs.get_entity(bound[1].0).is_err(), "the figure");
    let creature = ecs.entity(bound[0].0);
    assert!(
        creature
            .get::<crate::creature::lookat::ActorReset>()
            .is_some_and(|r| !r.participant)
    );
    assert!(!creature.contains::<Acting>());
    assert!(creature.contains::<Released>());
}

/// `CutscenePlayer::Start` (0x007CD0D0) sets +0x99 bit 1, with which Update's state 2 suspends the current area
/// (`CCArea::SuspendForCutscene` 0x0067C980 with emit 1, 0x007E3F76): an object of that area outside the party is
/// shown, and filed for its throttle's wake; one of another area is not touched.
#[test]
fn start_suspends_the_current_area_showing_its_objects() {
    let (mut world, area, elsewhere) = staged_areas();
    let here = world.add(ObjectType::Creature, "here", "here", area, Vec3::ZERO.core());
    let away = world.add(ObjectType::Creature, "away", "away", elsewhere, Vec3::ZERO.core());
    for o in [here, away] {
        world.model_state_mut(o).unwrap().shown_in_room = false;
    }
    woken(&mut world);
    let playing = play(blank_cut());
    suspend_area(&mut world, &playing);
    assert!(world.model_state(here).unwrap().shown_in_room);
    assert!(woken(&mut world).contains(&here));
    assert!(
        !world.model_state(away).unwrap().shown_in_room,
        "another area's object is not the suspend's"
    );
}

/// Once started, with +0x99 bit 2 clear, each object the player bound is shown in its room (slot 0x134 with 1,
/// 0x007E4089-0x007E409F), wherever it stands, and filed for its throttle's wake; one already shown is not filed
/// again.
#[test]
fn start_shows_each_object_the_player_bound() {
    let (mut world, _, elsewhere) = staged_areas();
    let hidden = world.add(ObjectType::Creature, "hidden", "hidden", elsewhere, Vec3::ZERO.core());
    let shown = world.add(ObjectType::Creature, "shown", "shown", elsewhere, Vec3::ZERO.core());
    world.model_state_mut(hidden).unwrap().shown_in_room = false;
    world.model_state_mut(shown).unwrap().shown_in_room = true;
    woken(&mut world);
    let mut playing = play(cut_of(0.0, vec![blank_actor(), blank_actor()]));
    playing.actors[0].object = Some(hidden);
    playing.actors[1].object = Some(shown);
    suspend_area(&mut world, &playing);
    assert!(world.model_state(hidden).unwrap().shown_in_room);
    assert!(world.model_state(shown).unwrap().shown_in_room);
    assert_eq!(woken(&mut world), vec![hidden]);
}

/// `Actor::Reset` (0x007D8920) at the teardown (0x007E10A0) on every actor, its look-at part told whether the cut's
/// conversation lists the creature (`FindConversationParticipant` 0x007CD250); the model's held light subset
/// (`SetModelPlace` 0x007CF450) goes with the cut.
#[test]
fn the_teardown_resets_each_actor_and_lets_its_light_subset_go() {
    /// Fixture: the subset a cut set.
    const HELD: i32 = 4;
    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let mut playing = play_line(cut_of(0.0, vec![blank_actor(), blank_actor()]));
    let mut participants = Participants::default();
    let mut entities = Vec::new();
    for (i, tag) in ["listed", "unlisted"].into_iter().enumerate() {
        let object = world.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO.core());
        let entity = ecs
            .spawn((Transform::default(), crate::render::lights::HeldSubset(HELD), Acting))
            .id();
        playing.actors[i].entity = Some(entity);
        playing.actors[i].object = Some(object);
        if i == 0 {
            participants.add_participant(object, None);
        }
        entities.push(entity);
    }
    release_now(&mut ecs, playing, &mut world, Some(&mut participants));
    let listed = ecs.get::<crate::creature::lookat::ActorReset>(entities[0]).unwrap();
    let unlisted = ecs.get::<crate::creature::lookat::ActorReset>(entities[1]).unwrap();
    assert!(listed.participant && !unlisted.participant);
    for e in entities {
        assert!(ecs.get::<crate::render::lights::HeldSubset>(e).is_none());
    }
}

/// `Actor::Reset` (0x007D8920) removes each clip the actor put on its model (`RemoveAnimation` 0x007CE290 for every
/// clip record, the loop at 0x007D8940, and for the pose clips at 0x007D89FE on): at the teardown the cut's clips
/// are stopped on a mapped creature, and a clip the cut did not put on plays on.
#[test]
fn actor_reset_0x007d8920_stops_each_clip_the_cut_put_on_the_model() {
    let (cuts, own) = (AnimationNodeIndex::new(1), AnimationNodeIndex::new(2));
    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let mut playing = play(cut_of(0.0, vec![blank_actor()]));
    let mut player = AnimationPlayer::default();
    player.start(cuts);
    player.start(own);
    let entity = ecs.spawn((Transform::default(), player, Acting)).id();
    playing.actors[0].entity = Some(entity);
    playing.actors[0].stop_names.insert(cuts, "clip".into());
    release_now(&mut ecs, playing, &mut world, None);
    let player = ecs.get::<AnimationPlayer>(entity).unwrap();
    assert!(!player.is_playing_animation(cuts));
    assert!(player.is_playing_animation(own));
}

#[test]
fn flushing_release_before_next_line_bind_preserves_placeable_original_transform() {
    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let original = Transform::from_translation(BOUND_AT).with_rotation(Quat::from_rotation_z(0.0));
    let askew = Transform::from_translation(Vec3::new(12.79, -43.96, 0.0))
        .with_rotation(Quat::from_rotation_z(25_f32.to_radians()));

    let (first, bound) = bound_cut(&mut ecs, &mut world, area, &[ObjectType::Placeable], Some(a_line()));
    let (entity, door_id) = bound[0];
    // Simulate Line 1's stage pose moving and rotating the door askew.
    ecs.entity_mut(entity).insert(askew);

    let mut later = bevy::ecs::world::CommandQueue::default();
    release(&mut later, first, &mut world, None, None);
    // Applying `later` before the next line snapshots `drawings.places()` restores `original`.
    later.apply(&mut ecs);
    let snap = *ecs.get::<Transform>(entity).unwrap();
    assert_eq!(snap.translation, original.translation);
    assert!(snap.rotation.dot(original.rotation).abs() > 0.9999);

    // Bind Line 2 from the flushed transform, move askew again, and release Line 2.
    let mut second = Playing::of_line(
        "line2".into(),
        cut_of(0.0, vec![blank_actor()]),
        (Vec3::ZERO, Quat::IDENTITY),
        Some(a_line()),
        false,
    );
    second.actors[0].bind_drawing(entity, door_id, snap);
    record_bind(&mut second.player, &second.cut.actors[0], door_id, &world);
    ecs.entity_mut(entity).insert(askew);

    release_now(&mut ecs, second, &mut world, None);
    let final_tf = *ecs.get::<Transform>(entity).unwrap();
    assert_eq!(final_tf.translation, original.translation);
    assert!(final_tf.rotation.dot(original.rotation).abs() > 0.9999);
}

/// `CutscenePlayer::skipped` (+0x1B4) is distinct from `GameModeDialog::continueWaitsForClick` (+0x1B4): an unskipped
/// `NoVOIngame` line cut with `PlayUntilVo` lets its `ActionSound` / `ActionSpeakLine` audio play out on release,
/// while a skipped line cut stops both (0x007D9209, 0x007D9760).
#[test]
fn unskipped_no_vo_line_cut_release_lets_sounds_and_voice_play_out() {
    use crate::audio::{Hush, VoiceSlot};
    use crate::conversation::cutscene::CutsceneSound;

    for skipped in [false, true] {
        let mut ecs = World::new();
        ecs.init_resource::<Messages<Hush>>();
        ecs.init_resource::<Messages<CutsceneSound>>();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let (mut playing, _) = bound_cut(&mut ecs, &mut world, area, &[ObjectType::Creature], Some(a_line()));
        playing.cut.play_until_vo_completes = true;
        playing.no_voice = true;
        playing.voiced = Some(36454);
        playing.cut.actors[0]
            .actions
            .push(action_of(crate::conversation::cutscene::SPEAK_LINE));
        if skipped {
            playing.player.mark_skipped_to_end();
        }
        release_now(&mut ecs, playing, &mut world, None);
        let sounds: Vec<_> = ecs
            .resource::<Messages<CutsceneSound>>()
            .iter_current_update_messages()
            .cloned()
            .collect();
        assert_eq!(sounds, [CutsceneSound::Release { stop: skipped }]);
        let hushes: Vec<_> = ecs
            .resource::<Messages<Hush>>()
            .iter_current_update_messages()
            .map(|h| h.0)
            .collect();
        assert_eq!(hushes, skipped.then_some(VoiceSlot::Conversation).as_slice());
    }
}
