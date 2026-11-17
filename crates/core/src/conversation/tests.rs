//! The conversation area's rule tests, by the mechanism they ask.

use super::Scripts;
use super::ambient::*;
use super::asking::*;
use super::dialogue_mode::handle_select_response_message;
use super::file::*;
use super::globals::ConversationGlobals;
use super::line_rules::*;
use super::scene_objects::*;
use super::tags::*;
use super::walk::*;
use crate::math::Vec3;
use crate::scripting::strings::wcstol as string_to_int;
use crate::world::World;
use std::collections::HashSet;

/// `CAmbientDialogManager::PlayLine` (0x006FE4A0): 7.0 at the line's start (0x006FE501), 2.0 once its voice started
/// (0x006FE72E); the voice's own length is waited on by the update, not put in the timer.
#[test]
fn play_line_0x006fe4a0_times_a_bark_two_seconds_voiced_and_seven_without() {
    assert_eq!(bark_seconds(false), BARK_SECONDS);
    assert_eq!(bark_seconds(true), VOICED_BARK_SECONDS);
}

/// `StartAmbient` (0x006FF9E0) first calls `Clear(owner, 0, 0)` (0x006FFA0C to 0x006FFA11): the entries keyed by the owner
/// or whose conversation has it as a participant end, the speaker's face easing to rest (flag 0); the others stay.
#[test]
fn start_ambient_0x006ff9e0_clears_the_owners_barks_letting_the_face_ease() {
    let clear = BarkClear::of(7, false);
    assert!(!clear.cancel_fade, "the flag pushed at 0x006FFA0C is 0");
    let held = [
        ActiveBark {
            owner: 7,
            participants: &[],
            started: 0.0,
        },
        ActiveBark {
            owner: 3,
            participants: &[3, 7],
            started: 0.0,
        },
        ActiveBark {
            owner: 4,
            participants: &[4, 8],
            started: 0.0,
        },
    ];
    assert_eq!(clear.ended(&held, &BarkBuckets::default()), [1, 0]);
}

/// `StartAmbient` (0x006FF9E0) inserts its entry (0x004D5FD0 at 0x006FFA7F) after the clear: the map's growth counts the
/// entries the clear left. Four held, the owner's one cleared: the insert over three takes no bucket, where one over
/// four would.
#[test]
fn start_ambient_0x006ff9e0_inserts_over_the_entries_the_clear_left() {
    let held = [
        ActiveBark {
            owner: 7,
            participants: &[],
            started: 0.0,
        },
        ActiveBark {
            owner: 2,
            participants: &[],
            started: 0.0,
        },
        ActiveBark {
            owner: 4,
            participants: &[],
            started: 0.0,
        },
        ActiveBark {
            owner: 6,
            participants: &[],
            started: 0.0,
        },
    ];
    let buckets = BarkBuckets::default();
    let left = held.len() - BarkClear::of(7, false).ended(&held, &buckets).len();
    let mut after = buckets;
    after.insert(left);
    assert_eq!(after, BarkBuckets::default(), "three held: no bucket taken");
    let mut before = buckets;
    before.insert(held.len());
    assert_ne!(before, BarkBuckets::default(), "four held would take one");
}
use crate::world::state::object::ObjectType;

/// A world with two creatures and a placeable in one area: the three ids.
fn bark_pair_world() -> (World, u32, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let speaker = world.add(ObjectType::Creature, "speaker", "s", area, Vec3::ZERO);
    let listener = world.add(ObjectType::Creature, "listener", "l", area, Vec3::new(2.0, 0.0, 0.0));
    let sign = world.add(ObjectType::Placeable, "sign", "p", area, Vec3::new(4.0, 0.0, 0.0));
    (world, speaker, listener, sign)
}

/// `CAmbientDialogManager::PlayLine` (0x006FE4A0): a line with no voice in game plays none (0x006FE6D0 jumps past
/// `PlayVoice`), so the 2.0 of a started voice (0x006FE72E) is never stored and the timer stays the 7.0 of 0x006FE501.
#[test]
fn play_line_0x006fe4a0_a_line_without_voice_keeps_the_seven_seconds() {
    assert_eq!(bark_seconds(false), 7.0);
    assert_ne!(bark_seconds(false), bark_seconds(true));
}

/// `CAmbientDialogManager::PlayLine` (0x006FE4A0): a speaker and a listener that differ, both creatures, are each given
/// the other as its slot 1 look-at target: the speaker first (0x006FE7F6), then the listener (0x006FE808).
#[test]
fn play_line_0x006fe4a0_turns_the_speaker_and_the_listener_to_each_other() {
    let (mut world, speaker, listener, _) = bark_pair_world();
    play_line_look_ats(&mut world, speaker, listener);
    assert_eq!(
        world.talk_look_ats,
        [(speaker, Some(listener)), (listener, Some(speaker))]
    );
}

/// `CAmbientDialogManager::PlayLine` (0x006FE4A0): a line whose listener is its speaker sets no look-at (`cmp [esi+4],
/// eax; jz` at 0x006FE7CE).
#[test]
fn play_line_0x006fe4a0_a_speaker_listening_to_itself_sets_no_look_at() {
    let (mut world, speaker, ..) = bark_pair_world();
    play_line_look_ats(&mut world, speaker, speaker);
    assert!(world.talk_look_ats.is_empty());
}

/// `CAmbientDialogManager::PlayLine` (0x006FE4A0): the pair is set only where both are creatures (`GetCreatureById` of
/// the listener null at 0x006FE7E3, of the speaker at 0x006FE7E7): a placeable or no object on either side sets
/// neither's.
#[test]
fn play_line_0x006fe4a0_sets_no_look_at_unless_both_are_creatures() {
    let (mut world, speaker, listener, sign) = bark_pair_world();
    for other in [sign, crate::scripting::value::OBJECT_INVALID] {
        play_line_look_ats(&mut world, speaker, other);
        play_line_look_ats(&mut world, other, listener);
        assert!(world.talk_look_ats.is_empty(), "{other}");
    }
}

/// `CAmbientDialogManager::PlayLine` (0x006FE4A0) reads the listener `Arm` stored (+8, 0x006FF3D9), which
/// `Conversation::PlayLine` took from `LineListener` (0x007F02F0 at 0x007F2085): the line's Listener tag resolved
/// against the conversation's owner, else the conversation's other party (+0x2C, 0x007F0399).
#[test]
fn play_line_0x006fe4a0_listens_by_the_lines_tag_or_else_the_other_party() {
    let (mut world, speaker, listener, _) = bark_pair_world();
    let area = world.get(speaker).unwrap().area;
    let initiator = world.add(ObjectType::Creature, "initiator", "i", area, Vec3::new(6.0, 0.0, 0.0));
    // The line names its listener: that one, not the other party.
    let named = listener_of(&world, speaker, "listener", initiator);
    assert_eq!(named, listener);
    play_line_look_ats(&mut world, speaker, named);
    assert_eq!(
        world.talk_look_ats,
        [(speaker, Some(listener)), (listener, Some(speaker))]
    );
    world.talk_look_ats.clear();
    // A tag that resolves to no one: the other party.
    let fallen = listener_of(&world, speaker, "nobody", initiator);
    assert_eq!(fallen, initiator);
    play_line_look_ats(&mut world, speaker, fallen);
    assert_eq!(
        world.talk_look_ats,
        [(speaker, Some(initiator)), (initiator, Some(speaker))]
    );
}

/// A conversation with no other party (a slideshow's, `Open(-1, -1, name)`): a line with no listener of its own has none,
/// and `PlayLine` (0x006FE4A0) sets no look-at.
#[test]
fn play_line_0x006fe4a0_a_conversation_with_no_other_party_sets_no_look_at() {
    let (mut world, speaker, ..) = bark_pair_world();
    let other = crate::scripting::value::OBJECT_INVALID;
    let listener = listener_of(&world, speaker, "nobody", other);
    play_line_look_ats(&mut world, speaker, listener);
    assert!(world.talk_look_ats.is_empty());
}

/// `CAmbientDialogManager::EndEntry` (0x006FF020) undoes `PlayLine`'s pair on the entry's key and the conversation's
/// other party, not on the line's speaker and listener: slot 1 cleared (-1) on the owner (0x006FF10D), then on the
/// other party (0x006FF12E), after the line's own writes.
#[test]
fn end_entry_0x006ff020_clears_the_look_at_of_the_owner_and_the_other_party() {
    let (mut world, speaker, listener, _) = bark_pair_world();
    play_line_look_ats(&mut world, speaker, listener);
    end_entry_look_ats(&mut world, speaker, listener);
    assert_eq!(
        world.talk_look_ats,
        [
            (speaker, Some(listener)),
            (listener, Some(speaker)),
            (speaker, None),
            (listener, None)
        ]
    );
}

/// `CAmbientDialogManager::EndEntry` (0x006FF020): each clear is made only on a creature (`GetCreatureById` null at
/// 0x006FF105 and 0x006FF126): an owner that is a placeable and a conversation with no other party clear nothing, and
/// one of the two being a creature still has its own cleared.
#[test]
fn end_entry_0x006ff020_clears_no_look_at_of_what_is_no_creature() {
    let (mut world, speaker, _, sign) = bark_pair_world();
    end_entry_look_ats(&mut world, sign, crate::scripting::value::OBJECT_INVALID);
    assert!(world.talk_look_ats.is_empty());
    end_entry_look_ats(&mut world, sign, speaker);
    assert_eq!(world.talk_look_ats, [(speaker, None)]);
}

/// `CAmbientDialogManager::Update` (0x006FF570) drains its restore queue with `SwapRemoveAt(0)` (0x0071D580, called at
/// 0x006FF897) while it is not empty: the first is taken, the last moved into its place, and so on.
#[test]
fn restore_order_takes_the_first_then_each_last() {
    assert_eq!(restore_order(0), Vec::<usize>::new());
    assert_eq!(restore_order(1), [0]);
    assert_eq!(restore_order(2), [0, 1]);
    assert_eq!(restore_order(4), [0, 3, 2, 1]);
    assert_eq!(restore_order(5), [0, 4, 3, 2, 1]);
}

/// `CClientExoApp::GetCreatureById` (0x005D58C0): an id naming a creature (type byte +0x14 == 6, 0x005D58EC..0x005D58F5)
/// gives that creature (slot +0x10, 0x005D58FC), so `EndEntry`'s look-at is cleared on it.
#[test]
fn get_creature_by_id_0x005d58c0_gives_the_creature_an_id_names() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    end_entry_look_ats(&mut world, a, b);
    assert_eq!(world.talk_look_ats, [(a, None), (b, None)]);
}

/// `CClientExoApp::GetCreatureById` (0x005D58C0, JNZ at 0x005D58F5): an object that is no creature (a placeable, a
/// trigger, an item, an area) gives none.
#[test]
fn get_creature_by_id_0x005d58c0_gives_none_for_an_object_that_is_no_creature() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    for kind in [ObjectType::Placeable, ObjectType::Trigger, ObjectType::Item] {
        let thing = world.add(kind, "t", "t", area, Vec3::ZERO);
        end_entry_look_ats(&mut world, thing, area);
        assert!(world.talk_look_ats.is_empty(), "{kind:?}");
    }
}

/// `CClientExoApp::GetCreatureById` (0x005D58C0, JNZ at 0x005D58E3, JZ at 0x005D58EA): an id naming no object
/// (OBJECT_INVALID, an id never given) gives none, beside a creature that still gives itself.
#[test]
fn get_creature_by_id_0x005d58c0_gives_none_for_an_id_naming_no_object() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let npc = world.add(ObjectType::Creature, "npc", "npc", area, Vec3::ZERO);
    end_entry_look_ats(&mut world, crate::scripting::value::OBJECT_INVALID, npc + 1000);
    assert!(world.talk_look_ats.is_empty());
    end_entry_look_ats(&mut world, crate::scripting::value::OBJECT_INVALID, npc);
    assert_eq!(world.talk_look_ats, [(npc, None)]);
}

/// `GameModeDialog::AbortConversation` (0x0068F470, JZ at 0x0068F4DD): an owner `GetCreatureById` (0x005D58C0) finds no
/// creature for (a placeable, an id naming no object) has nothing resumed.
#[test]
fn abort_conversation_0x0068f470_resumes_nothing_for_an_owner_that_is_no_creature() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let door = world.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
    abort_conversation(&mut world, door);
    abort_conversation(&mut world, door + 1000);
    assert!(world.effects_requests.is_empty());
}

/// `GameModeDialog::AbortConversation` (0x0068F470, CALL at 0x0068F4E1): the dialogue mode's owner, found as a creature
/// (`GetCreatureById` 0x005D58C0), has its effects resumed; an owner already reset (-1), none.
#[test]
fn abort_conversation_0x0068f470_resumes_the_owners_effects() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let npc = world.add(ObjectType::Creature, "npc", "npc", area, Vec3::ZERO);
    abort_conversation(&mut world, crate::scripting::value::OBJECT_INVALID);
    assert!(world.effects_requests.is_empty());
    abort_conversation(&mut world, npc);
    assert_eq!(
        world.effects_requests,
        [(npc, crate::world::state::effects_holder::HolderEffects::Resume)]
    );
}

/// `ReleaseParticipant` (0x007F0790) restores a cut actor's ambient pattern before the release, only when the record's
/// value is above 0: the creature is then ENABLED (its other bits kept) with that pattern, so the release hands it back to
/// its ambient behaviour; -1 (no record value) and 0 leave it as it was.
#[test]
fn a_release_restores_the_ambient_pattern_only_above_zero() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let npc = world.add(ObjectType::Creature, "npc", "npc", area, Vec3::ZERO);
    world
        .get_mut(npc)
        .unwrap()
        .locals
        .ints
        .insert(AMBIENT_SYSTEM_STATE.into(), 0x02);
    for none in [-1, 0] {
        assert!(!restore_ambient(&mut world, npc, none));
    }
    let o = world.get(npc).unwrap();
    assert_eq!(o.locals.ints.get(AMBIENT_SYSTEM_STATE), Some(&0x02));
    assert!(!o.locals.ints.contains_key(AMBIENT_ANIM_PATTERN));
    assert!(restore_ambient(&mut world, npc, 4));
    let o = world.get(npc).unwrap();
    assert_eq!(o.locals.ints.get(AMBIENT_SYSTEM_STATE), Some(&0x03));
    assert_eq!(o.locals.ints.get(AMBIENT_ANIM_PATTERN), Some(&4));
    assert!(
        !restore_ambient(&mut world, 0xdead_beef, 4),
        "no such object: nothing to restore"
    );
}

/// `Conversation::ReleaseLookAt` (0x007F2800): a creature whose AMBIENT_SYSTEM_STATE has ENABLED and which is not in the party
/// pool is handed back to its ambient behaviour (AMBIENT_CONTINUE, 1026, to itself); any other, the hero with the bit set
/// among them, has the pause made current. Its CREATURE_SPAWN_DEAD then decides the replay: set, the pause is played again
/// where no effect shows an animation.
#[test]
fn a_release_hands_an_ambient_creature_back_and_pauses_the_rest() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let npc = world.add(ObjectType::Creature, "npc", "npc", area, Vec3::ZERO);
    let hero = world.hero();
    for o in [npc, hero] {
        world
            .get_mut(o)
            .unwrap()
            .locals
            .ints
            .insert(AMBIENT_SYSTEM_STATE.into(), AMBIENT_ENABLED);
    }
    let mut f = crate::scripting::commands::Functions::new(&mut world);
    let shown = f.release_look_at(npc, None).unwrap();
    assert_eq!(
        shown,
        ReleaseShown {
            pause: false,
            replay: None
        }
    );
    let shown = f.release_look_at(hero, None).unwrap();
    assert!(shown.pause && shown.replay.is_none());
    f.world
        .get_mut(npc)
        .unwrap()
        .locals
        .ints
        .insert(crate::game::effects::death::SPAWN_DEAD.into(), -1);
    assert_eq!(f.release_look_at(npc, None).unwrap().replay, Some(1));
    let mut told = Vec::new();
    while let Some((to, q)) = world.next_given_to() {
        told.push((to, q.event.kind));
    }
    assert_eq!(told, [(npc, AMBIENT_CONTINUE), (npc, AMBIENT_CONTINUE)]);
}

/// `ReplayEffectAnimation` (0x006964D0, at 0x007F2B22) plays through `CCCreature::Play` (0x006AA7E0) with the fourth argument set
/// (`PUSH 0x1` at 0x00696566), so a release that replays lets go of the creature's pair (0x006AA83B); one that replays
/// nothing plays nothing, and the rate runs on.
#[test]
fn a_release_that_replays_lets_go_of_the_pair() {
    use crate::animation::sync_align::{ATTACKER_ATTACH_EVENT, HOOK_ID, on_attach_point_event};
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let npc = world.add(ObjectType::Creature, "npc", "npc", area, Vec3::ZERO);
    let partner = world.add(ObjectType::Creature, "partner", "partner", area, Vec3::ZERO);
    world.get_mut(partner).unwrap().creature.crust_nodes = vec![(HOOK_ID, Vec3::ZERO)];
    world.get_mut(npc).unwrap().creature.root_node = Some((Vec3::ZERO, crate::math::Quat::IDENTITY));
    world.sync_bind(npc, partner);
    on_attach_point_event(&mut world, npc, ATTACKER_ATTACH_EVENT, "3");
    assert!(world.sync_rate_runs(npc));
    let mut f = crate::scripting::commands::Functions::new(&mut world);
    assert_eq!(f.release_look_at(npc, None).unwrap().replay, None);
    assert!(f.world.sync_rate_runs(npc), "nothing replayed");
    f.world
        .get_mut(npc)
        .unwrap()
        .locals
        .ints
        .insert(crate::game::effects::death::SPAWN_DEAD.into(), -1);
    assert_eq!(f.release_look_at(npc, None).unwrap().replay, Some(1));
    assert!(!world.sync_rate_runs(npc));
}

/// A host whose ground rises with x (z = x / 2) west of x = 10 and has none from there, where nothing overlaps.
struct Slope;
impl crate::world::game::Data for Slope {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ground_height(&self, at: Vec3) -> Option<f32> {
        (at.x < 10.0).then_some(at.x / 2.0)
    }
    fn capsule_overlaps(&self, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
        Some(false)
    }
    fn controllers_overlap(
        &self,
        _: crate::world::placement::Placed,
        _: crate::world::placement::Placed,
    ) -> Option<bool> {
        Some(false)
    }
}

/// A world whose controlled creature (the hero) stands in an area, with a creature outside the party at `at`: in that
/// area, or in none of its own (its area id naming the module, which is no area) where `in_area` is false.
fn released(at: Vec3, in_area: bool) -> (World, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.hero();
    world.get_mut(hero).unwrap().area = area;
    world.party_state.selection.put(&[hero]);
    let home = if in_area { area } else { world.module() };
    let npc = world.add(ObjectType::Creature, "npc", "npc", home, at);
    (world, npc)
}

fn release_at(at: Vec3, in_area: bool) -> Vec3 {
    let (mut world, npc) = released(at, in_area);
    let mut f = crate::scripting::commands::Functions::new(&mut world);
    f.data = Some(&Slope);
    f.release_look_at(npc, None).unwrap();
    world.get(npc).unwrap().position
}

/// `CCCreature::SnapToGround` (0x006A5DE0) does nothing for a creature with no area of its own (slot 0xA0 `GetArea`
/// 0x00695CD0 null, the JZ at 0x006A5E1F), even where the controlled creature's area lets the release place it: it
/// keeps its place, the ground under it notwithstanding.
#[test]
fn snap_to_ground_0x006a5de0_leaves_a_creature_in_no_area_where_it_is() {
    assert_eq!(release_at(Vec3::new(4.0, 3.0, 9.0), false), Vec3::new(4.0, 3.0, 9.0));
}

/// In an area, the place's z becomes `GroundHeight` (CALL 0x00685430 at 0x006A5E5D, its answer stored at 0x006A5E62)
/// under the creature's own x and y, which are kept.
#[test]
fn snap_to_ground_0x006a5de0_puts_the_creature_on_the_ground_under_its_x_and_y() {
    assert_eq!(release_at(Vec3::new(4.0, 3.0, 9.0), true), Vec3::new(4.0, 3.0, 2.0));
    assert_eq!(release_at(Vec3::new(6.0, -1.0, -5.0), true), Vec3::new(6.0, -1.0, 3.0));
}

/// A host whose ground is at z = 1 everywhere and whose `GetSafeLocation` answers `found` (none: no spot, its answer not
/// 1; a spot it finds is on that ground, its snap argument being 1 at 0x007F28D9), recording the radius it was asked
/// with.
struct Safe {
    found: Option<Vec3>,
    radius: std::cell::Cell<Option<f32>>,
}
impl crate::world::game::Data for Safe {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(1.0)
    }
    fn capsule_overlaps(&self, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
        Some(false)
    }
    fn controllers_overlap(
        &self,
        _: crate::world::placement::Placed,
        _: crate::world::placement::Placed,
    ) -> Option<bool> {
        Some(false)
    }
    fn safe_location(&self, _: Vec3, max_radius: f32, _: &crate::world::placement::SafeProbe) -> Option<Option<Vec3>> {
        self.radius.set(Some(max_radius));
        Some(self.found)
    }
}

/// The hero's place after a release with the controlled creature's area there, the safe search answering `found`, and
/// the radius it was asked with.
fn release_pooled(found: Option<Vec3>) -> (Vec3, Option<f32>) {
    let (mut world, _) = released(Vec3::ZERO, true);
    let hero = world.hero();
    world.get_mut(hero).unwrap().position = Vec3::new(4.0, 3.0, 9.0);
    let safe = Safe {
        found,
        radius: std::cell::Cell::new(None),
    };
    let mut f = crate::scripting::commands::Functions::new(&mut world);
    f.data = Some(&safe);
    f.release_look_at(hero, None).unwrap();
    (world.get(hero).unwrap().position, safe.radius.get())
}

/// `ReleaseLookAt` (0x007F2800): a party-pool member is put where `GetSafeLocation` finds a spot within 20.0 (0x00AE72FC,
/// 0x007F28E5), at the spot's x and y and not its own, through `SetPosition` (0x007F2948), whose snap for a creature
/// gives the ground's z there.
#[test]
fn release_look_at_0x007f2800_puts_a_pool_member_at_the_safe_spot() {
    let (at, radius) = release_pooled(Some(Vec3::new(7.0, 8.0, 1.0)));
    assert_eq!(at, Vec3::new(7.0, 8.0, 1.0));
    assert_eq!(radius, Some(20.0));
}

/// Where `GetSafeLocation` finds no spot (`cmp eax, 1; jnz` at 0x007F2907), the pool member is left where it stands:
/// no `SetPosition`, and no ground snap in its place.
#[test]
fn release_look_at_0x007f2800_leaves_a_pool_member_with_no_safe_spot_where_it_is() {
    assert_eq!(release_pooled(None).0, Vec3::new(4.0, 3.0, 9.0));
}

/// With no controlled creature's area (`GetControlledCreatureArea` null, `jz` at 0x007F2893), nothing is placed: a
/// creature in an area keeps its place, the ground under it notwithstanding.
#[test]
fn release_look_at_0x007f2800_places_nothing_without_a_controlled_area() {
    let (mut world, npc) = released(Vec3::new(4.0, 3.0, 9.0), true);
    let hero = world.hero();
    world.get_mut(hero).unwrap().area = crate::scripting::value::OBJECT_INVALID;
    let mut f = crate::scripting::commands::Functions::new(&mut world);
    f.data = Some(&Slope);
    f.release_look_at(npc, None).unwrap();
    assert_eq!(world.get(npc).unwrap().position, Vec3::new(4.0, 3.0, 9.0));
}

/// The release turns the creature's movement controller on again (`mov byte [esi+0xAA5], 1` at 0x007F2A9D).
#[test]
fn release_look_at_0x007f2800_enables_the_movement_controller() {
    let (mut world, npc) = released(Vec3::ZERO, true);
    world.movement_off.insert(npc);
    assert!(!world.movement_enabled(npc));
    crate::scripting::commands::Functions::new(&mut world).release_look_at(npc, None);
    assert!(world.movement_enabled(npc));
}

/// `RestoreLodState` (0x006952C0) runs first, for any object (0x007F2839): a placeable has its kept levels back, and
/// nothing of the creature's release is done for it (no shown result).
#[test]
fn release_look_at_0x007f2800_restores_any_objects_lod_state_first() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    let o = world.get_mut(door).unwrap();
    o.unavailable_levels = 0b1110;
    o.saved_unavailable_levels = 0b0100;
    let shown = crate::scripting::commands::Functions::new(&mut world).release_look_at(door, None);
    assert_eq!(shown, None);
    assert_eq!(world.get(door).unwrap().unavailable_levels, 0b0100);
    assert!(world.release_shown.is_empty());
}

/// `ObjectTimer::Update` on the creature (0x007F2B0B): a creature held through some frames (its update returning before
/// its timer, 0x006BE51C) is given one frame at its first update after the release, not the time it was held; one held
/// as long and let go without the release is given all of it.
#[test]
fn release_look_at_0x007f2800_restarts_the_creatures_timer() {
    let mut world = World::default();
    world.slice.set_clock(|| 0);
    let area = world.get(world.hero()).unwrap().area;
    let [released, held]: [u32; 2] = std::array::from_fn(|i| {
        let id = world.add(ObjectType::Creature, &format!("c{i}"), "", area, Vec3::ZERO);
        let o = world.get_mut(id).unwrap();
        o.active = true;
        o.state.insert("ai_level", 1);
        id
    });
    for _ in 0..2 {
        crate::ai::ai_slice::run_pass(&mut world, 16.0, false, &mut |_, _| {});
    }
    assert_eq!(world.update_ms(released, 16.0), 16.0);
    world.frozen.extend([released, held]);
    for _ in 0..5 {
        crate::ai::ai_slice::run_pass(&mut world, 16.0, false, &mut |_, _| {});
    }
    world.frozen.clear();
    crate::scripting::commands::Functions::new(&mut world).release_look_at(released, None);
    crate::ai::ai_slice::run_pass(&mut world, 16.0, false, &mut |_, _| {});
    assert_eq!(world.update_ms(released, 16.0), 16.0, "counted from the release");
    assert_eq!(world.update_ms(held, 16.0), 96.0, "the held time handed back");
}

/// A placeable's `ObjectTimer` is set to the world clock at its release too (`ObjectTimer::Update` at 0x007F2B50): its
/// next reading counts from the release; one not released counts from when its timer was last set.
#[test]
fn release_look_at_0x007f2800_restarts_a_placeables_timer() {
    let mut world = World::default();
    world.slice.set_clock(|| 0);
    let area = world.get(world.hero()).unwrap().area;
    let [released, kept]: [u32; 2] = std::array::from_fn(|i| {
        let id = world.add(ObjectType::Placeable, &format!("p{i}"), "", area, Vec3::ZERO);
        world.get_mut(id).unwrap().active = true;
        id
    });
    // Their updates held, so that no pass reads the timers between.
    world.frozen.extend([released, kept]);
    crate::ai::ai_slice::run_pass(&mut world, 16.0, false, &mut |_, _| {});
    for p in [released, kept] {
        assert_eq!(world.slice.object_timer_update(p), 0.0, "a timer not yet set");
    }
    for _ in 0..3 {
        crate::ai::ai_slice::run_pass(&mut world, 16.0, false, &mut |_, _| {});
    }
    assert_eq!(
        crate::scripting::commands::Functions::new(&mut world).release_look_at(released, None),
        None
    );
    crate::ai::ai_slice::run_pass(&mut world, 16.0, false, &mut |_, _| {});
    assert_eq!(
        world.slice.object_timer_update(released),
        16.0,
        "counted from the release"
    );
    assert_eq!(world.slice.object_timer_update(kept), 64.0);
}

/// Fixture: one frame of the world's clock, in milliseconds.
const FRAME_MS: f32 = 16.0;
/// Fixture: the frames a creature is held for.
const HELD_FRAMES: usize = 5;

/// A world whose pass has run twice, with an active creature of AI level 1 in the hero's area that has then been held
/// (its update returning at its head, 0x006BE51C) for [`HELD_FRAMES`] frames and is held no more.
fn held_creature() -> (World, u32) {
    let mut world = World::default();
    world.slice.set_clock(|| 0);
    let area = world.get(world.hero()).unwrap().area;
    let c = world.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let o = world.get_mut(c).unwrap();
    o.active = true;
    o.state.insert("ai_level", 1);
    for _ in 0..2 {
        crate::ai::ai_slice::run_pass(&mut world, FRAME_MS, false, &mut |_, _| {});
    }
    world.frozen.insert(c);
    for _ in 0..HELD_FRAMES {
        crate::ai::ai_slice::run_pass(&mut world, FRAME_MS, false, &mut |_, _| {});
    }
    world.frozen.clear();
    (world, c)
}

/// `SendAmbientContinue` (0x007F26F0) does nothing for a null creature (`JZ` at 0x007F271C): no event, no update.
#[test]
fn send_ambient_continue_0x007f26f0_a_null_creature_gets_nothing() {
    let mut world = World::default();
    let before = world.queue_len();
    send_ambient_continue(
        &mut crate::scripting::commands::Functions::new(&mut world),
        crate::scripting::value::OBJECT_INVALID,
    );
    assert_eq!(world.queue_len(), before);
    assert!(crate::frame::take_owed(&mut world).is_empty());
}

/// The event is 0x402 (0x007F2765) to the creature, which is its creator (+0x24, 0x007F2773), its target (+0x28,
/// 0x007F2791) and its object 0 (`SetObject(0, id)` at 0x007F2780).
#[test]
fn send_ambient_continue_0x007f26f0_sends_0x402_with_the_creature_as_creator_target_and_object_0() {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    send_ambient_continue(&mut crate::scripting::commands::Functions::new(&mut world), c);
    let (to, q) = world.next_given_to().expect("the event, delivered at once");
    assert_eq!(AMBIENT_CONTINUE, 0x402);
    assert_eq!(
        (to, q.event.kind, q.event.creator, q.event.target),
        (c, AMBIENT_CONTINUE, c, c)
    );
    assert_eq!(q.event.objects, [c]);
    assert!(world.next_given_to().is_none(), "one event");
}

/// `AIMaster::DeliverNow` (0x0064AD80, CALL at 0x007F27A4) runs the event before it returns: with a script runner the
/// creature's handler has run inside the call and nothing is left queued.
#[test]
fn send_ambient_continue_0x007f26f0_delivers_the_event_at_once() {
    use crate::scripting::commands::names::{GET_COMMAND_TYPE, GET_CURRENT_COMMAND, INT_TO_STRING, PRINT_STRING};
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use std::sync::Arc;
    /// The creature's script: PrintString(IntToString(GetCommandType(GetCurrentCommand(OBJECT_SELF))), 0).
    struct Handler(Arc<Script>);
    impl crate::scripting::events::Scripts for Handler {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "npc_events").then(|| self.0.clone())
        }
    }
    let action = |command, args| Op::Action { command, args };
    let mut scripts = Handler(Arc::new(Script::assemble(
        "npc_events",
        vec![
            Op::Const(Value::Int(0)),
            Op::SelfObject,
            action(GET_CURRENT_COMMAND, 1),
            action(GET_COMMAND_TYPE, 1),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            Op::Retn,
        ],
    )));
    let mut world = World::default();
    let area = world.get(world.hero()).unwrap().area;
    let c = world.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    world.get_mut(c).unwrap().script = "npc_events".into();
    let mut f = crate::scripting::commands::Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    send_ambient_continue(&mut f, c);
    assert_eq!(f.log.len(), 1, "the handler printed inside the call: {:?}", f.log);
    assert!(!f.log[0].starts_with("event"), "it ran without failing: {:?}", f.log);
    assert!(!world.has_queued(AMBIENT_CONTINUE), "nothing waits for the dispatcher");
}

/// The call at 0x007F27B3 is the creature's own update (`CCCreature::Update` 0x006BE4B0, its slot 0x15C). For an active
/// creature that is no participant its `ObjectTimer` is read (0x006BE58D): the update is given all the time since the
/// creature's last one, the frames it was held, and the pass's next update counts from the call.
#[test]
fn send_ambient_continue_0x007f26f0_updates_the_creature_with_the_time_it_was_held() {
    let (mut world, c) = held_creature();
    send_ambient_continue(&mut crate::scripting::commands::Functions::new(&mut world), c);
    assert_eq!(
        crate::frame::take_owed(&mut world),
        [crate::frame::Owed {
            id: c,
            ms: FRAME_MS * HELD_FRAMES as f32,
            perceives: true,
        }]
    );
    crate::ai::ai_slice::run_pass(&mut world, FRAME_MS, false, &mut |_, _| {});
    assert_eq!(world.update_ms(c, FRAME_MS), FRAME_MS, "counted from the call");
}

/// `CCCreature::Update` (0x006BE4B0) returns at its head for a creature that is not active (+0x2C5, 0x006BE4D9) and, in
/// the dialogue mode, for one `GameModeDialog::IsParticipant` names (0x006BE51C), before its timer is read. While the
/// conversation is deleted (`~Conversation` 0x007F0F50 sets +0x94 at 0x007F0F80 before it releases) the creature is no
/// participant: the update runs, in a mode that does not perceive, with the held time the calls before it left unread.
#[test]
fn send_ambient_continue_0x007f26f0_updates_no_inactive_creature_and_no_participant() {
    let (mut world, c) = held_creature();
    world.get_mut(c).unwrap().active = false;
    send_ambient_continue(&mut crate::scripting::commands::Functions::new(&mut world), c);
    assert!(crate::frame::take_owed(&mut world).is_empty(), "not active: no update");
    world.get_mut(c).unwrap().active = true;
    world.switch_mode_at_once(crate::gui::GameMode::Explore, true);
    world.switch_mode_at_once(crate::gui::GameMode::Dialog, true);
    world.frozen.insert(c);
    send_ambient_continue(&mut crate::scripting::commands::Functions::new(&mut world), c);
    assert!(
        crate::frame::take_owed(&mut world).is_empty(),
        "a participant: no update"
    );
    world.conversation_ending = true;
    send_ambient_continue(&mut crate::scripting::commands::Functions::new(&mut world), c);
    assert_eq!(
        crate::frame::take_owed(&mut world),
        [crate::frame::Owed {
            id: c,
            ms: FRAME_MS * HELD_FRAMES as f32,
            perceives: false,
        }]
    );
}

/// The ground is asked from the creature's own z (+0x128 stored into the place at 0x006A5E4C), which `GroundHeight`
/// answers where it meets nothing: the creature keeps its z.
#[test]
fn snap_to_ground_0x006a5de0_keeps_the_own_z_where_no_ground_is_met() {
    assert_eq!(release_at(Vec3::new(12.0, 3.0, 9.0), true), Vec3::new(12.0, 3.0, 9.0));
}

/// The guard against a far ground (0x006A5E77..0x006A5E9B) measures the found ground against the ground cached under
/// the creature's own place (`RefreshGroundCache` 0x006954C0): for its own place they are one ground, so a creature far
/// above the ground is still put on it, with no ray and no fall back to the cache.
#[test]
fn snap_to_ground_0x006a5de0_puts_a_creature_far_above_the_ground_on_it() {
    assert_eq!(release_at(Vec3::new(4.0, 3.0, 500.0), true), Vec3::new(4.0, 3.0, 2.0));
    assert_eq!(release_at(Vec3::new(4.0, 3.0, -500.0), true), Vec3::new(4.0, 3.0, 2.0));
}

/// What the walk has said, as a test gives it: the once-a-conversation lines and the count of lines passed over.
fn said(once: &HashSet<u32>, passed: u32) -> Spoken {
    Spoken {
        used: once.clone(),
        passed,
    }
}

/// The fixtures' condition or action, and line: the file's own.
type C = Check;
type L = FileLine;

/// Scripts that answer by name and record what ran and which flags were set.
#[derive(Default)]
struct Recorder {
    ran: Vec<String>,
    set: Vec<(String, i32, bool)>,
    flags: Vec<(String, i32, bool)>,
}
impl Scripts for Recorder {
    fn run(&mut self, _: &mut World, name: &str, _: u32) -> Result<Option<i32>, String> {
        self.ran.push(name.to_string());
        match name {
            "yes" => Ok(Some(1)),
            "no" => Ok(Some(0)),
            _ => Err("no such script".into()),
        }
    }
    fn plot_flag(&mut self, _: &mut World, plot: &str, flag: i32, _: u32) -> bool {
        self.flags.iter().any(|f| f.0 == plot && f.1 == flag && f.2)
    }
    fn set_plot_flag(&mut self, _: &mut World, plot: &str, flag: i32, value: bool, _: u32) {
        self.set.push((plot.to_string(), flag, value));
    }
    fn release_look_at(&mut self, world: &mut World, creature: u32) -> Option<ReleaseShown> {
        crate::scripting::commands::Functions::new(world).release_look_at(creature, None)
    }
    fn deliver_now(&mut self, world: &mut World, receiver: u32, event: crate::scripting::events::EventData) {
        crate::scripting::commands::Functions::new(world).run_event_script(receiver, event);
    }
}

fn scripted(script: &str) -> C {
    C {
        script: script.into(),
        ..C::default()
    }
}

/// A line is offered only if every one of its checks passes, and all of them are asked even after one fails
/// (`IsLineAvailable` 0x007F0D30 ANDs without short-circuit): a plot condition's script is still run.
#[test]
fn a_failed_script_condition_still_asks_the_plot_condition() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let l = L {
        condition: C {
            script: "no".into(),
            plot: "p".into(),
            flag: 3,
            test: 1,
            ..C::default()
        },
        ..L::default()
    };
    let ok = is_line_available(&mut world, &mut scripts, 0, &said(&HashSet::new(), 0), 0, &l);
    assert!(!ok);
    assert_eq!(scripts.ran, ["no"]);
    // The plot was asked too: the same line with its flag set and a passing script is offered.
    scripts.flags.push(("p".into(), 3, true));
    let l = L {
        condition: C {
            script: "yes".into(),
            ..l.condition
        },
        ..L::default()
    };
    assert!(is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::new(), 0),
        0,
        &l
    ));
    // And a conversation that passed over 1000 lines in a row offers nothing more.
    assert!(!is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::new(), PASS_LIMIT),
        0,
        &l
    ));
}

/// A condition leaves its parameter and its line's ambient flag for the script to read, with or without a script
/// (stores at 0x007F0486 and 0x007F04CA).
#[test]
fn a_condition_leaves_its_globals_even_without_a_script() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let l = L {
        ambient: true,
        condition: C {
            parameter: 9,
            ..C::default()
        },
        ..L::default()
    };
    assert!(script_holds(&mut world, &mut scripts, 0, &l));
    assert_eq!(
        world.conversation_globals,
        ConversationGlobals {
            parameter: 9,
            ambient: true
        }
    );
}

/// An action writes its plot flag whatever the script did (a script that cannot be run still answers false but the flag is
/// set), any flag the action names passed on (RunAction 0x007EEDC0, 0x007EEE59).
#[test]
fn an_action_sets_its_flag_even_when_its_script_fails() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let failing = C {
        script: "missing".into(),
        plot: "p".into(),
        flag: 2,
        test: 1,
        parameter: 4,
    };
    assert!(!run_action(&mut world, &mut scripts, 0, &failing, true));
    assert_eq!(scripts.set, [("p".to_string(), 2, true)]);
    assert_eq!(world.conversation_globals.parameter, 4);
    let none = C {
        plot: "p".into(),
        ..C::default()
    };
    assert!(run_action(&mut world, &mut scripts, 0, &none, false));
    assert_eq!(
        scripts.set.last(),
        Some(&("p".to_string(), 0, false)),
        "a flag the line lacks is 0 (GetLineActionPlotFlag 0x007EFA00), passed on as any other"
    );
}

/// What an action's script and plot step saw, in order: a script run (its name, OBJECT_SELF, the globals then), a flag
/// set (plot, flag, value, owner).
#[derive(Debug, PartialEq)]
enum Step {
    Ran(String, u32, ConversationGlobals),
    Set(String, i32, bool, u32),
}

/// Scripts that log each step; "zero" returns 0, "missing" cannot be run.
#[derive(Default)]
struct Log(Vec<Step>);
impl Scripts for Log {
    fn run(&mut self, world: &mut World, name: &str, owner: u32) -> Result<Option<i32>, String> {
        self.0.push(Step::Ran(name.into(), owner, world.conversation_globals));
        match name {
            "missing" => Err("no such script".into()),
            "zero" => Ok(Some(0)),
            _ => Ok(Some(1)),
        }
    }
    fn plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: u32) -> bool {
        false
    }
    fn set_plot_flag(&mut self, _: &mut World, plot: &str, flag: i32, value: bool, owner: u32) {
        self.0.push(Step::Set(plot.into(), flag, value, owner));
    }
    fn release_look_at(&mut self, _: &mut World, _: u32) -> Option<ReleaseShown> {
        None
    }
    fn deliver_now(&mut self, _: &mut World, _: u32, _: crate::scripting::events::EventData) {}
}

/// RunAction 0x007EEDC0: the app's +0x210 (the parameter, 0x007EEDF1) and +0x214 (the ambient flag, 0x007EEE00) are set
/// before the script runs, so it reads them, and are left so after.
#[test]
fn run_action_0x007eedc0_sets_the_globals_before_its_script_and_leaves_them() {
    let mut world = World::default();
    let mut log = Log::default();
    let action = C {
        script: "s".into(),
        parameter: 7,
        ..C::default()
    };
    let globals = ConversationGlobals {
        parameter: 7,
        ambient: true,
    };
    run_action(&mut world, &mut log, 3, &action, true);
    assert_eq!(log.0, [Step::Ran("s".into(), 3, globals)]);
    assert_eq!(world.conversation_globals, globals, "not restored");
    // An action with neither script nor plot still sets them (0x007EEDF1 precedes every test).
    run_action(&mut world, &mut log, 3, &C::default(), false);
    assert_eq!(world.conversation_globals, ConversationGlobals::default());
}

/// RunAction 0x007EEDC0: no script (0x007EEE0A) runs none and answers true (BL = 1, 0x007EEE0E).
#[test]
fn run_action_0x007eedc0_with_no_script_runs_none_and_answers_true() {
    let mut world = World::default();
    let mut log = Log::default();
    assert!(run_action(&mut world, &mut log, 3, &C::default(), false));
    assert!(log.0.is_empty());
}

/// RunAction 0x007EEDC0: a script is run with the owner (+0x28) as OBJECT_SELF; the answer is RunScript's (`setnz` at
/// 0x007EEE3E), not the script's own return: one returning 0 answers true, a missing one false.
#[test]
fn run_action_0x007eedc0_answers_whether_its_script_could_run() {
    let mut world = World::default();
    let mut log = Log::default();
    assert!(run_action(&mut world, &mut log, 3, &scripted("zero"), false));
    assert!(!run_action(&mut world, &mut log, 3, &scripted("missing"), false));
    assert!(matches!(&log.0[0], Step::Ran(n, 3, _) if n == "zero"));
    assert!(matches!(&log.0[1], Step::Ran(n, 3, _) if n == "missing"));
}

/// RunAction 0x007EEDC0: the test is written as a bool (`setnz` at 0x007EEE96), the flag and the owner passed on as they
/// are, after the script (0x007EEE55 follows it).
#[test]
fn run_action_0x007eedc0_writes_its_test_as_the_flags_value_after_the_script() {
    let mut world = World::default();
    let mut log = Log::default();
    for (test, value) in [(0, false), (1, true), (255, true)] {
        let action = C {
            script: "s".into(),
            plot: "p".into(),
            flag: 130,
            test,
            ..C::default()
        };
        assert!(run_action(&mut world, &mut log, 3, &action, false));
        let steps = std::mem::take(&mut log.0);
        assert!(matches!(&steps[0], Step::Ran(n, 3, _) if n == "s"), "the script first");
        assert_eq!(steps[1], Step::Set("p".into(), 130, value, 3), "test {test}");
    }
}

/// RunAction 0x007EEDC0: an action with no plot (empty GUID, 0x007EEE59 `jz`) sets no flag.
#[test]
fn run_action_0x007eedc0_with_no_plot_sets_no_flag() {
    let mut world = World::default();
    let mut log = Log::default();
    let action = C {
        script: "s".into(),
        flag: 2,
        test: 1,
        ..C::default()
    };
    assert!(run_action(&mut world, &mut log, 3, &action, false));
    assert!(!log.0.iter().any(|s| matches!(s, Step::Set(..))));
}

/// `MarkLineSeenInGame` (0x007F1700) pushes a Visibility 2 line's text onto the party's vector unless it is there
/// already, so the vector `CCParty::WriteToSave` (0x006343A0) writes holds each line once, in the order first spoken.
#[test]
fn lines_seen_in_game_are_kept_once_in_the_order_spoken() {
    let mut world = World::default();
    let mut once = HashSet::new();
    for (i, text) in [30, 10, 30, 20, 10].into_iter().enumerate() {
        let line = L {
            visibility: 2,
            text,
            ..L::default()
        };
        spoken(&mut world, &mut once, i as u32, &line);
    }
    assert_eq!(world.lines_spoken, [30, 10, 20]);
    assert_eq!(
        crate::game::party::membership::write_to_save(&world).seen_lines,
        [30, 10, 20]
    );
}

/// A line shown once is not offered again in its conversation (1) or in the game (2).
#[test]
fn visibility_hides_a_line_once_spoken() {
    let mut world = World::default();
    let mut once = HashSet::new();
    let (a, b, c) = (
        L {
            visibility: 1,
            ..L::default()
        },
        L {
            visibility: 2,
            text: 77,
            ..L::default()
        },
        L::default(),
    );
    for (i, l) in [&a, &b, &c].into_iter().enumerate() {
        assert!(visible(&world, &once, i as u32, l));
        spoken(&mut world, &mut once, i as u32, l);
    }
    assert!(!visible(&world, &once, 0, &a));
    assert!(!visible(&world, &once, 1, &b));
    assert!(visible(&world, &once, 2, &c));
    // Visibility 2 outlives the conversation: another one's once-set does not matter.
    assert!(!visible(&world, &HashSet::new(), 5, &b));
}

/// Whether `IsLineAvailable` (0x007F0D30) offers line `i` of a conversation whose used list is `once`, the line holding
/// no condition.
fn offered(world: &mut World, once: &HashSet<u32>, i: u32, l: &L) -> bool {
    is_line_available(world, &mut Recorder::default(), 0, &said(once, 0), i, l)
}

/// `WasLineUsedThisConversation` (0x007F05B0) answers false for a Visibility 1 line its conversation's list (+0x60) does
/// not hold (`VectorContains` 0x008663A0 at 0x007F0605): `IsLineAvailable` offers it.
#[test]
fn was_line_used_this_conversation_0x007f05b0_an_unused_once_line_is_offered() {
    let mut world = World::default();
    let l = L {
        visibility: 1,
        ..L::default()
    };
    assert!(offered(&mut world, &HashSet::new(), 3, &l));
    assert!(offered(&mut world, &HashSet::from([2, 4]), 3, &l));
}

/// A Visibility 1 line once spoken (`MarkLineUsedThisConversation` 0x007F1640 pushes its index) is used: `IsLineAvailable`
/// refuses it (`SETZ AL` at 0x007F0DF6, ANDed in).
#[test]
fn was_line_used_this_conversation_0x007f05b0_a_spoken_once_line_is_refused() {
    let mut world = World::default();
    let mut once = HashSet::new();
    let l = L {
        visibility: 1,
        ..L::default()
    };
    spoken(&mut world, &mut once, 3, &l);
    assert!(!visible(&world, &once, 3, &l));
    assert!(!offered(&mut world, &once, 3, &l));
}

/// The list holds line indices (`push_back(&line)` at 0x007F1695, `VectorContains(&line)` at 0x007F0605): another line of
/// the same text is still offered once one is spoken.
#[test]
fn was_line_used_this_conversation_0x007f05b0_is_by_index_not_text() {
    let mut world = World::default();
    let mut once = HashSet::new();
    let l = L {
        visibility: 1,
        text: 50,
        ..L::default()
    };
    spoken(&mut world, &mut once, 3, &l);
    assert!(offered(&mut world, &once, 4, &l));
    assert!(!offered(&mut world, &once, 3, &l));
}

/// Only Visibility 1 is checked (`CMP EAX,1; JNZ` at 0x007F05F8 to `XOR AL,AL`): a line of Visibility 0 (or none, which
/// ReadDword's default makes 0, 0x004E433A) or 2 is never used this conversation, even with its index in the list.
#[test]
fn was_line_used_this_conversation_0x007f05b0_only_visibility_one_is_used() {
    let mut world = World::default();
    let once = HashSet::from([3]);
    for visibility in [0, 2] {
        let l = L {
            visibility,
            text: 50,
            ..L::default()
        };
        assert!(offered(&mut world, &once, 3, &l), "visibility {visibility}");
    }
    // Speaking a Visibility 0 line many times leaves it offered.
    let mut once = HashSet::new();
    let l = L::default();
    for _ in 0..3 {
        spoken(&mut world, &mut once, 3, &l);
    }
    assert!(once.is_empty());
    assert!(offered(&mut world, &once, 3, &l));
}

/// The list is the conversation's own (+0x60 of the `Conversation`): a new conversation, its list empty, offers the
/// line again.
#[test]
fn was_line_used_this_conversation_0x007f05b0_a_new_conversation_offers_it_again() {
    let mut world = World::default();
    let mut once = HashSet::new();
    let l = L {
        visibility: 1,
        ..L::default()
    };
    spoken(&mut world, &mut once, 3, &l);
    assert!(!offered(&mut world, &once, 3, &l));
    assert!(offered(&mut world, &HashSet::new(), 3, &l));
}

/// A Visibility 2 line of text `text`.
fn once_in_game(text: u32) -> L {
    L {
        visibility: 2,
        text,
        ..L::default()
    }
}

/// `WasLineSeenInGame` (0x007F0C80) answers false for a Visibility 2 line whose text the party's list (+0x2F0) does not
/// hold (`VectorContains` 0x008663A0 at 0x007F0CFE): `IsLineAvailable` offers it.
#[test]
fn was_line_seen_in_game_0x007f0c80_an_unseen_line_is_offered() {
    let mut world = World::default();
    world.lines_spoken = vec![10, 30];
    assert!(offered(&mut world, &HashSet::new(), 3, &once_in_game(20)));
}

/// A Visibility 2 line once spoken (`MarkLineSeenInGame` 0x007F1700 pushes its text's id) is seen: `IsLineAvailable`
/// refuses it (`SETZ` at 0x007F0DEA, ANDed in).
#[test]
fn was_line_seen_in_game_0x007f0c80_a_spoken_line_is_refused() {
    let mut world = World::default();
    let mut once = HashSet::new();
    let l = once_in_game(20);
    assert!(offered(&mut world, &once, 3, &l));
    spoken(&mut world, &mut once, 3, &l);
    assert!(!visible(&world, &once, 3, &l));
    assert!(!offered(&mut world, &once, 3, &l));
}

/// The list holds the text's string reference (GetLineText 0x007EF520, the id at +4 read at 0x007F0CEC), not the line's
/// index: another line of the same text is refused, and one at the same index with other text is offered.
#[test]
fn was_line_seen_in_game_0x007f0c80_is_by_text_not_index() {
    let mut world = World::default();
    let mut once = HashSet::new();
    spoken(&mut world, &mut once, 3, &once_in_game(20));
    assert!(!offered(&mut world, &once, 7, &once_in_game(20)));
    assert!(offered(&mut world, &once, 3, &once_in_game(21)));
}

/// The list is the party's (+0x2F0 at 0x007F0CF8), for the game: a new conversation, its own used list empty, still
/// refuses a line seen in another.
#[test]
fn was_line_seen_in_game_0x007f0c80_a_seen_line_stays_refused_in_a_new_conversation() {
    let mut world = World::default();
    let mut first = HashSet::new();
    spoken(&mut world, &mut first, 3, &once_in_game(20));
    assert!(!offered(&mut world, &HashSet::new(), 3, &once_in_game(20)));
    assert!(!offered(&mut world, &HashSet::new(), 0, &once_in_game(20)));
}

/// Only Visibility 2 is checked (`CMP EAX,2; JNZ` at 0x007F0CC9 to `XOR AL,AL`): a line of Visibility 0 (or none, which
/// ReadDword's default makes 0, 0x004E433A) or 1 is not seen in the game though its text is in the list.
#[test]
fn was_line_seen_in_game_0x007f0c80_only_visibility_two_is_seen() {
    let mut world = World::default();
    world.lines_spoken = vec![20];
    for visibility in [0, 1] {
        let l = L {
            visibility,
            text: 20,
            ..L::default()
        };
        assert!(offered(&mut world, &HashSet::new(), 3, &l), "visibility {visibility}");
    }
}

/// Scripts that log, in order, each script run and each plot flag asked. "set" sets flag 1 of plot "p" as it runs,
/// "yes" answers 1, "no" 0; any other cannot be run. A flag asked is set where a script set it.
#[derive(Default)]
struct Asks {
    log: Vec<String>,
    set: bool,
}
impl Scripts for Asks {
    fn run(&mut self, _: &mut World, name: &str, _: u32) -> Result<Option<i32>, String> {
        self.log.push(format!("run {name}"));
        match name {
            "set" => {
                self.set = true;
                Ok(Some(1))
            }
            "yes" => Ok(Some(1)),
            "no" => Ok(Some(0)),
            _ => Err("no such script".into()),
        }
    }
    fn plot_flag(&mut self, _: &mut World, plot: &str, flag: i32, _: u32) -> bool {
        self.log.push(format!("ask {plot} {flag}"));
        self.set && plot == "p" && flag == 1
    }
    fn set_plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: bool, _: u32) {}
    fn release_look_at(&mut self, _: &mut World, _: u32) -> Option<ReleaseShown> {
        None
    }
    fn deliver_now(&mut self, _: &mut World, _: u32, _: crate::scripting::events::EventData) {}
}

/// A line whose condition runs `script` and tests flag 1 of plot "p" against `test` (no plot where `test` is None).
fn conditioned(script: &str, test: Option<u8>) -> L {
    L {
        condition: C {
            script: script.into(),
            plot: if test.is_some() { "p".into() } else { String::new() },
            flag: 1,
            test: test.unwrap_or(0),
            ..C::default()
        },
        ..L::default()
    }
}

/// `IsLineAvailable` (0x007F0D30): a line with no condition, not seen nor used, under [`PASS_LIMIT`] is available.
#[test]
fn is_line_available_0x007f0d30_a_plain_line_is_available() {
    let mut world = World::default();
    let mut scripts = Asks::default();
    assert!(is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::new(), 0),
        0,
        &L::default()
    ));
    assert!(scripts.log.is_empty(), "no condition, nothing run or asked");
}

/// The condition script's answer (`RunLineConditionScript` 0x007F0420, its AL kept at 0x007F0D84 and ANDed at
/// 0x007F0E01): a script answering 0, or one that cannot be run, refuses the line; one answering 1 lets it be.
#[test]
fn is_line_available_0x007f0d30_a_failed_condition_script_refuses() {
    let mut world = World::default();
    for (script, available) in [("yes", true), ("no", false), ("missing", false)] {
        let mut scripts = Asks::default();
        let ok = is_line_available(
            &mut world,
            &mut scripts,
            0,
            &said(&HashSet::new(), 0),
            0,
            &conditioned(script, None),
        );
        assert_eq!(ok, available, "{script}");
    }
}

/// The plot condition (`PlotConditionHolds` 0x007EF090, ANDed at 0x007F0DFD) with the test made a bool (`TEST AL,AL;
/// SETNZ AL` at 0x007F0DAA): a clear flag holds for test 0 and refuses for 1 and 255.
#[test]
fn is_line_available_0x007f0d30_a_plot_condition_that_fails_refuses() {
    let mut world = World::default();
    for (test, available) in [(0, true), (1, false), (255, false)] {
        let mut scripts = Asks::default();
        let ok = is_line_available(
            &mut world,
            &mut scripts,
            0,
            &said(&HashSet::new(), 0),
            0,
            &conditioned("", Some(test)),
        );
        assert_eq!(ok, available, "test {test}");
    }
}

/// `WasLineSeenInGame` (0x007F0C80) and `WasLineUsedThisConversation` (0x007F05B0), each negated (`SETZ` at 0x007F0DEA
/// and 0x007F0DF6) and ANDed in: a Visibility 2 line whose text is seen, or a Visibility 1 line used, is refused.
#[test]
fn is_line_available_0x007f0d30_a_seen_or_used_line_is_refused() {
    let mut world = World::default();
    world.lines_spoken = vec![20];
    let mut scripts = Asks::default();
    let seen = L {
        visibility: 2,
        text: 20,
        ..L::default()
    };
    assert!(!is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::new(), 0),
        0,
        &seen
    ));
    let used = L {
        visibility: 1,
        ..L::default()
    };
    assert!(!is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::from([4]), 0),
        4,
        &used
    ));
    assert!(is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::from([4]), 0),
        5,
        &used
    ));
}

/// The passed-over count (+0x90, `CMP 0x3E8; SETC BL` at 0x007F0D6B): under [`PASS_LIMIT`] a line may be available, at
/// it or past it none is.
#[test]
fn is_line_available_0x007f0d30_refuses_from_the_pass_limit_on() {
    let mut world = World::default();
    let mut scripts = Asks::default();
    for (passed, available) in [
        (0, true),
        (PASS_LIMIT - 1, true),
        (PASS_LIMIT, false),
        (PASS_LIMIT + 1, false),
    ] {
        let ok = is_line_available(
            &mut world,
            &mut scripts,
            0,
            &said(&HashSet::new(), passed),
            0,
            &L::default(),
        );
        assert_eq!(ok, available, "passed {passed}");
    }
}

/// Every check is asked (the ANDs at 0x007F0DF9..0x007F0E07 follow all the calls): a failing script still has its plot
/// asked, and a line refused for the pass limit, or for being seen or used, still runs its script and asks its plot.
#[test]
fn is_line_available_0x007f0d30_asks_every_check_without_short_circuit() {
    let mut world = World::default();
    let mut scripts = Asks::default();
    assert!(!is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::new(), 0),
        0,
        &conditioned("no", Some(0))
    ));
    assert_eq!(scripts.log, ["run no", "ask p 1"]);

    let mut scripts = Asks::default();
    let l = conditioned("yes", Some(0));
    assert!(!is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::new(), PASS_LIMIT),
        0,
        &l
    ));
    assert_eq!(scripts.log, ["run yes", "ask p 1"], "past the limit");

    world.lines_spoken = vec![20];
    let mut scripts = Asks::default();
    let seen = L {
        visibility: 2,
        text: 20,
        ..conditioned("yes", Some(0))
    };
    assert!(!is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::new(), 0),
        0,
        &seen
    ));
    assert_eq!(scripts.log, ["run yes", "ask p 1"], "seen");

    let mut scripts = Asks::default();
    let used = L {
        visibility: 1,
        ..conditioned("yes", Some(0))
    };
    assert!(!is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::from([0]), 0),
        0,
        &used
    ));
    assert_eq!(scripts.log, ["run yes", "ask p 1"], "used");
}

/// The condition script runs first (0x007F0D79), the plot is asked after (0x007F0DC0): a script that sets the flag the
/// plot tests makes the plot condition hold.
#[test]
fn is_line_available_0x007f0d30_runs_the_script_before_asking_the_plot() {
    let mut world = World::default();
    let mut scripts = Asks::default();
    let l = conditioned("set", Some(1));
    assert!(is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::new(), 0),
        0,
        &l
    ));
    assert_eq!(scripts.log, ["run set", "ask p 1"]);
}

fn npc(children: &[u32]) -> L {
    L {
        children: children.into(),
        ..L::default()
    }
}
fn reply(children: &[u32]) -> L {
    L {
        player: true,
        text: 1,
        children: children.into(),
        ..L::default()
    }
}

fn worded(text: u32) -> L {
    L { text, ..L::default() }
}

/// `Conversation::GetLine` (0x0068D840) answers the struct at `base + index*8` of the lines list: the line at that
/// position, in list order.
#[test]
fn get_line_0x0068d840_answers_the_line_at_its_list_position() {
    let lines = vec![Some(worded(10)), Some(worded(20)), Some(worded(30))];
    assert_eq!(line_at(&lines, 0).map(|l| l.text), Some(10));
    assert_eq!(line_at(&lines, 1).map(|l| l.text), Some(20));
    assert_eq!(line_at(&lines, 2).map(|l| l.text), Some(30));
}

/// A null reference (offset -1, `GenericRef::GetStructReader` 0x004D53EB) gives the empty reader: no line, whatever its
/// neighbours hold.
#[test]
fn get_line_0x0068d840_answers_no_line_for_a_null_reference() {
    let lines = vec![Some(worded(10)), None, Some(worded(30))];
    assert!(line_at(&lines, 1).is_none());
    assert_eq!(line_at(&lines, 0).map(|l| l.text), Some(10));
    assert_eq!(line_at(&lines, 2).map(|l| l.text), Some(30));
}

/// A reference pointing outside the file's data (0x004D5405-0x004D5411) also gives the empty reader. The loader
/// stores None for it, and that slot answers no line just as a null reference does, here as the list's last element.
#[test]
fn get_line_0x0068d840_answers_no_line_for_a_reference_outside_the_file() {
    let lines = vec![Some(worded(10)), Some(worded(20)), None];
    assert!(line_at(&lines, 2).is_none());
    assert_eq!(line_at(&lines, 1).map(|l| l.text), Some(20));
}

/// GetLine only reads: the list is left as it was, and the same index answers the same line again.
#[test]
fn get_line_0x0068d840_only_reads() {
    let lines = vec![Some(worded(10)), None, Some(worded(30))];
    let first = line_at(&lines, 2).unwrap();
    let again = line_at(&lines, 2).unwrap();
    assert!(std::ptr::eq(first, again));
    assert_eq!(lines.len(), 3);
    assert!(lines[1].is_none());
    assert_eq!(
        lines.iter().map(|l| l.as_ref().map(|l| l.text)).collect::<Vec<_>>(),
        [Some(10), None, Some(30)]
    );
}

/// `FirstAvailable` (0x007F1100) reads each candidate with GetLine. A candidate that is no line (an empty reader) is
/// never offered, and the search goes on to the next one.
#[test]
fn first_available_passes_over_an_index_get_line_answers_none_for() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let lines = vec![Some(npc(&[1, 2])), None, Some(npc(&[]))];
    let once = HashSet::new();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[1, 2], false, &said(&once, 0));
    assert_eq!(found, Some(2));
}

/// An NPC line whose condition runs `script`.
fn npc_if(script: &str) -> L {
    L {
        condition: scripted(script),
        ..L::default()
    }
}

/// `FirstAvailable` (0x007F1100) walks the candidates in their list's order (EBX from 0, 0x007F11CA) and answers the
/// first NPC line whose `IsLineAvailable` holds (0x007F11E5): the list's order counts, not the lines' indices.
#[test]
fn first_available_0x007f1100_answers_the_first_available_in_list_order() {
    let mut world = World::default();
    let lines = vec![Some(npc_if("no")), Some(npc_if("yes")), Some(npc_if("yes"))];
    let once = HashSet::new();
    let mut scripts = Recorder::default();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0, 1, 2], false, &said(&once, 0));
    assert_eq!(found, Some(1));
    let mut scripts = Recorder::default();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[2, 1], false, &said(&once, 0));
    assert_eq!(found, Some(2));
}

/// Only an NPC line ('NTRY', `CMP EAX, 0x5952544E` at 0x007F11B5) is answered: a player reply whose condition would
/// hold is passed over, and the search goes on to the next candidate.
#[test]
fn first_available_0x007f1100_passes_over_a_reply() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let held = L {
        condition: scripted("yes"),
        ..reply(&[])
    };
    let lines = vec![Some(held), Some(npc(&[]))];
    let once = HashSet::new();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0, 1], false, &said(&once, 0));
    assert_eq!(found, Some(1));
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0], false, &said(&once, 0));
    assert_eq!(found, None);
}

/// The label test (0x007F11B5) comes before `IsLineAvailable` (0x007F11C1): a reply or a candidate that is no line
/// never has its condition script run nor its plot asked.
#[test]
fn first_available_0x007f1100_runs_no_condition_of_a_reply_or_no_line() {
    let mut world = World::default();
    let mut scripts = Asks::default();
    let held = L {
        player: true,
        ..conditioned("yes", Some(0))
    };
    let lines = vec![Some(held), None, Some(L::default())];
    let once = HashSet::new();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0, 1, 2], false, &said(&once, 0));
    assert_eq!(found, Some(2));
    assert!(scripts.log.is_empty(), "{:?}", scripts.log);
}

/// The search stops at the first available line (`JNZ 0x007F11E4` at 0x007F11C8): the candidates after it are not
/// evaluated, their conditions not run; the ones before it that failed had theirs run, in order.
#[test]
fn first_available_0x007f1100_evaluates_nothing_after_the_one_found() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let lines = vec![Some(npc_if("no")), Some(npc_if("yes")), Some(npc_if("no"))];
    let once = HashSet::new();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0, 1, 2], false, &said(&once, 0));
    assert_eq!(found, Some(1));
    assert_eq!(scripts.ran, ["no", "yes"]);
}

/// No candidate available, or none at all (`JBE` at 0x007F1111), answers -1 (`OR EAX, -1` at 0x007F11DA): none.
#[test]
fn first_available_0x007f1100_answers_none_when_nothing_is_available() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let lines = vec![Some(npc_if("no")), Some(npc_if("missing"))];
    let once = HashSet::new();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0, 1], false, &said(&once, 0));
    assert_eq!(found, None);
    assert_eq!(scripts.ran, ["no", "missing"]);
    let mut scripts = Recorder::default();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[], false, &said(&once, 0));
    assert_eq!(found, None);
    assert!(scripts.ran.is_empty());
}

/// `IsLineAvailable` is asked with the candidate's own index: a Visibility 1 line used in this conversation is passed
/// over, and the next line is answered.
#[test]
fn first_available_0x007f1100_asks_availability_by_the_candidates_index() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let once_line = L {
        visibility: 1,
        ..L::default()
    };
    let lines = vec![Some(once_line.clone()), Some(once_line)];
    let once = HashSet::from([0]);
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0, 1], false, &said(&once, 0));
    assert_eq!(found, Some(1));
}

/// A player reply whose condition runs `script`.
fn reply_if(script: &str) -> L {
    L {
        condition: scripted(script),
        ..reply(&[])
    }
}

/// `FirstAvailableReply` (0x007F11F0) walks the candidates in their list's order (EBX from 0, 0x007F12BA) and answers
/// the first player reply whose `IsLineAvailable` holds (0x007F12D5): the list's order counts, not the indices.
#[test]
fn first_available_reply_0x007f11f0_answers_the_first_available_in_list_order() {
    let mut world = World::default();
    let lines = vec![Some(reply_if("no")), Some(reply_if("yes")), Some(reply_if("yes"))];
    let once = HashSet::new();
    let mut scripts = Recorder::default();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0, 1, 2], true, &said(&once, 0));
    assert_eq!(found, Some(1));
    let mut scripts = Recorder::default();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[2, 1], true, &said(&once, 0));
    assert_eq!(found, Some(2));
}

/// Only a player reply ('RPLY', `CMP EAX, 0x594C5052` at 0x007F12A5) is answered: an NPC line whose condition would
/// hold is passed over, and the search goes on to the next candidate.
#[test]
fn first_available_reply_0x007f11f0_passes_over_an_npc_line() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let lines = vec![Some(npc_if("yes")), Some(reply(&[]))];
    let once = HashSet::new();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0, 1], true, &said(&once, 0));
    assert_eq!(found, Some(1));
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0], true, &said(&once, 0));
    assert_eq!(found, None);
}

/// The label test (0x007F12A5) comes before `IsLineAvailable` (0x007F12B1): an NPC line or a candidate that is no line
/// never has its condition script run nor its plot asked.
#[test]
fn first_available_reply_0x007f11f0_runs_no_condition_of_an_npc_line_or_no_line() {
    let mut world = World::default();
    let mut scripts = Asks::default();
    let plain_reply = L {
        player: true,
        ..L::default()
    };
    let lines = vec![Some(conditioned("yes", Some(0))), None, Some(plain_reply)];
    let once = HashSet::new();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0, 1, 2], true, &said(&once, 0));
    assert_eq!(found, Some(2));
    assert!(scripts.log.is_empty(), "{:?}", scripts.log);
}

/// The search stops at the first available reply (`JNZ 0x007F12D4` at 0x007F12B8): the candidates after it are not
/// evaluated; the ones before it that failed had theirs run, in order.
#[test]
fn first_available_reply_0x007f11f0_evaluates_nothing_after_the_one_found() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let lines = vec![Some(reply_if("no")), Some(reply_if("yes")), Some(reply_if("no"))];
    let once = HashSet::new();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0, 1, 2], true, &said(&once, 0));
    assert_eq!(found, Some(1));
    assert_eq!(scripts.ran, ["no", "yes"]);
}

/// No reply available, or no candidate at all (`JBE` at 0x007F1201), answers -1 (`OR EAX, -1` at 0x007F12CA): none.
#[test]
fn first_available_reply_0x007f11f0_answers_none_when_nothing_is_available() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let lines = vec![Some(reply_if("no")), Some(reply_if("missing"))];
    let once = HashSet::new();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[0, 1], true, &said(&once, 0));
    assert_eq!(found, None);
    assert_eq!(scripts.ran, ["no", "missing"]);
    let mut scripts = Recorder::default();
    let found = first_available(&mut world, &mut scripts, 0, &lines, &[], true, &said(&once, 0));
    assert_eq!(found, None);
    assert!(scripts.ran.is_empty());
}

/// `Advance` (0x007F1910) on an ambient line with no reply asks `FirstAvailableReply` over its children: an NPC child
/// that would hold is passed over and the reply after it is taken, its own NPC child played.
#[test]
fn first_available_reply_0x007f11f0_advance_ambient_takes_a_reply_not_an_npc_child() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let lines = vec![
        Some(npc(&[1, 2])),
        Some(npc_if("yes")),
        Some(reply(&[3])),
        Some(npc(&[])),
    ];
    let mut once = HashSet::new();
    let next = {
        let mut said = Spoken {
            used: std::mem::take(&mut once),
            passed: 0,
        };
        advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::ByItself)
    };
    assert_eq!(next, Some(3));
    assert!(scripts.ran.is_empty(), "{:?}", scripts.ran);
}

/// `Conversation::Start`'s probe over `starts`, every line worded (text 0 alone is empty) so the line found opens.
fn start_probe(scripts: &mut dyn Scripts, lines: &[Option<L>], starts: &[u32]) -> StartProbe {
    let mut world = World::default();
    let mut passed = 0;
    {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: std::mem::take(&mut passed),
        };
        probe_start(&mut world, scripts, 0, lines, starts, &mut said, |t| t == 0)
    }
}

/// A worded NPC line whose condition runs `script`.
fn worded_if(script: &str) -> L {
    L {
        text: 7,
        condition: scripted(script),
        ..L::default()
    }
}

/// `FirstAvailableStart` (0x007F14D0) gathers the starting list (12000) in its order (0x007F156E) and hands it to
/// `FirstAvailable` (0x007F1611): the first available start in that order opens, not the lowest index, and a line
/// outside the starting list is never a candidate.
#[test]
fn first_available_start_0x007f14d0_searches_the_starting_list_in_its_order() {
    let lines = vec![Some(worded_if("yes")), Some(worded_if("no")), Some(worded_if("yes"))];
    let mut scripts = Recorder::default();
    assert_eq!(start_probe(&mut scripts, &lines, &[1, 2, 0]), StartProbe::Opening(2));
    assert_eq!(scripts.ran, ["no", "yes"]);
    let mut scripts = Recorder::default();
    assert_eq!(start_probe(&mut scripts, &lines, &[1]), StartProbe::Refused);
    assert_eq!(scripts.ran, ["no"], "lines 0 and 2 are not starts");
}

/// Only an NPC line opens (`FirstAvailable`'s 'NTRY' test, 0x007F11B5): a player reply among the starts is passed over,
/// its condition not run, though it would hold.
#[test]
fn first_available_start_0x007f14d0_passes_over_a_reply_among_the_starts() {
    let start_reply = L {
        player: true,
        ..worded_if("yes")
    };
    let lines = vec![Some(start_reply), Some(worded(7))];
    let mut scripts = Recorder::default();
    assert_eq!(start_probe(&mut scripts, &lines, &[0, 1]), StartProbe::Opening(1));
    assert!(scripts.ran.is_empty(), "{:?}", scripts.ran);
    let mut scripts = Recorder::default();
    assert_eq!(start_probe(&mut scripts, &lines, &[0]), StartProbe::Refused);
}

/// The starts after the first available one are not evaluated (`FirstAvailable` returns at 0x007F11C8).
#[test]
fn first_available_start_0x007f14d0_evaluates_no_start_after_the_one_found() {
    let lines = vec![Some(worded_if("no")), Some(worded_if("yes")), Some(worded_if("no"))];
    let mut scripts = Recorder::default();
    assert_eq!(start_probe(&mut scripts, &lines, &[0, 1, 2]), StartProbe::Opening(1));
    assert_eq!(scripts.ran, ["no", "yes"]);
}

/// An empty starting list (count 0, `JBE` at 0x007F1525) or one with no available NPC line answers -1: the start is
/// refused, nothing run for an empty list.
#[test]
fn first_available_start_0x007f14d0_refuses_with_no_available_start() {
    let lines = vec![Some(worded_if("no")), Some(worded_if("missing"))];
    let mut scripts = Recorder::default();
    assert_eq!(start_probe(&mut scripts, &lines, &[]), StartProbe::Refused);
    assert!(scripts.ran.is_empty());
    let mut scripts = Recorder::default();
    assert_eq!(start_probe(&mut scripts, &lines, &[0, 1]), StartProbe::Refused);
    assert_eq!(scripts.ran, ["no", "missing"]);
}

/// `MarkLineUsedThisConversation` (0x007F1640): a Visibility 1 line spoken has its index pushed (0x007F1695), and from
/// then on `IsLineAvailable` refuses that index in this conversation.
#[test]
fn mark_line_used_this_conversation_0x007f1640_marks_a_visibility_1_line() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let mut once = HashSet::new();
    let l = L {
        visibility: 1,
        text: 9,
        ..L::default()
    };
    assert!(is_line_available(&mut world, &mut scripts, 0, &said(&once, 0), 4, &l));
    spoken(&mut world, &mut once, 4, &l);
    assert!(once.contains(&4));
    assert!(!is_line_available(&mut world, &mut scripts, 0, &said(&once, 0), 4, &l));
}

/// Any Visibility but 1 (`CMP EAX, 1; JNZ` at 0x007F1688) is not marked used in the conversation: 0 (also a missing
/// field's default), 2 and others leave the conversation's record as it was.
#[test]
fn mark_line_used_this_conversation_0x007f1640_marks_no_other_visibility() {
    for visibility in [0, 2, 3, -1] {
        let mut world = World::default();
        let mut once = HashSet::new();
        let l = L {
            visibility,
            text: 9,
            ..L::default()
        };
        spoken(&mut world, &mut once, 4, &l);
        assert!(once.is_empty(), "visibility {visibility}");
    }
}

/// The mark is the conversation's alone: a Visibility 1 line spoken adds nothing to the game's record of lines seen
/// (`World::lines_spoken`, written by `MarkLineSeenInGame` 0x007F1700 for Visibility 2 only).
#[test]
fn mark_line_used_this_conversation_0x007f1640_leaves_the_games_record_alone() {
    let mut world = World::default();
    let mut once = HashSet::new();
    let l = L {
        visibility: 1,
        text: 9,
        ..L::default()
    };
    spoken(&mut world, &mut once, 4, &l);
    assert!(world.lines_spoken.is_empty());
    assert_eq!(once, HashSet::from([4]));
}

/// The mark is by index (`push_back(&line)` at 0x007F1695), not by text: another Visibility 1 line with the same text
/// at another index is still available.
#[test]
fn mark_line_used_this_conversation_0x007f1640_marks_by_index_not_text() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let mut once = HashSet::new();
    let l = L {
        visibility: 1,
        text: 9,
        ..L::default()
    };
    spoken(&mut world, &mut once, 4, &l);
    assert!(!is_line_available(&mut world, &mut scripts, 0, &said(&once, 0), 4, &l));
    assert!(is_line_available(&mut world, &mut scripts, 0, &said(&once, 0), 5, &l));
}

/// `Advance` (0x007F1910) marks the reply taken (0x007F1640) before its action, and the mark stays when the action
/// cannot be run: the Visibility 1 reply is not offered again in the conversation.
#[test]
fn mark_line_used_this_conversation_0x007f1640_advance_marks_a_reply_whose_action_fails() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let failing = L {
        visibility: 1,
        action: scripted("missing"),
        ..reply(&[2])
    };
    let lines = vec![Some(npc(&[1])), Some(failing), Some(npc(&[]))];
    let mut once = HashSet::new();
    let next = {
        let mut said = Spoken {
            used: std::mem::take(&mut once),
            passed: 0,
        };
        let next = advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(1));
        once = said.used;
        next
    };
    assert_eq!(next, None);
    assert!(once.contains(&1));
    let offered = first_available(&mut world, &mut scripts, 0, &lines, &[1], true, &said(&once, 0));
    assert_eq!(offered, None);
}

/// `MarkLineSeenInGame` (0x007F1700): a Visibility 2 line spoken has its text's string reference pushed onto the
/// party's list (0x007F17B9), and from then on `IsLineAvailable` refuses it.
#[test]
fn mark_line_seen_in_game_0x007f1700_marks_a_visibility_2_lines_text() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let mut once = HashSet::new();
    let l = L {
        visibility: 2,
        text: 40,
        ..L::default()
    };
    assert!(is_line_available(&mut world, &mut scripts, 0, &said(&once, 0), 3, &l));
    spoken(&mut world, &mut once, 3, &l);
    assert_eq!(world.lines_spoken, [40]);
    assert!(!is_line_available(&mut world, &mut scripts, 0, &said(&once, 0), 3, &l));
}

/// Any Visibility but 2 (`CMP EAX, 2; JNZ` at 0x007F1769) adds nothing to the game's list: 0 (also a missing field's
/// default), 1 and others.
#[test]
fn mark_line_seen_in_game_0x007f1700_marks_no_other_visibility() {
    for visibility in [0, 1, 3, -1] {
        let mut world = World::default();
        let mut once = HashSet::new();
        let l = L {
            visibility,
            text: 40,
            ..L::default()
        };
        spoken(&mut world, &mut once, 3, &l);
        assert!(world.lines_spoken.is_empty(), "visibility {visibility}");
    }
}

/// The mark is the text's string reference (`GetLineText` +4 at 0x007F178C), not the index: another Visibility 2 line
/// of the same text, at any index or in another conversation, is refused too; one of another text is not.
#[test]
fn mark_line_seen_in_game_0x007f1700_marks_by_text_not_index() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let mut once = HashSet::new();
    let line = |text| L {
        visibility: 2,
        text,
        ..L::default()
    };
    spoken(&mut world, &mut once, 3, &line(40));
    assert!(!is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&once, 0),
        8,
        &line(40)
    ));
    let fresh = HashSet::new();
    assert!(
        !is_line_available(&mut world, &mut scripts, 0, &said(&fresh, 0), 3, &line(40)),
        "another conversation"
    );
    assert!(is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&once, 0),
        3,
        &line(41)
    ));
}

/// The game's mark leaves the conversation's own record (+0x60, `MarkLineUsedThisConversation` 0x007F1640) as it was.
#[test]
fn mark_line_seen_in_game_0x007f1700_leaves_the_conversations_record_alone() {
    let mut world = World::default();
    let mut once = HashSet::new();
    let l = L {
        visibility: 2,
        text: 40,
        ..L::default()
    };
    spoken(&mut world, &mut once, 3, &l);
    assert!(once.is_empty());
}

/// `Advance` (0x007F1910) marks the reply taken as seen in the game (0x007F1700) before its action, and the mark
/// stays when the action cannot be run.
#[test]
fn mark_line_seen_in_game_0x007f1700_advance_marks_a_reply_whose_action_fails() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let failing = L {
        visibility: 2,
        text: 40,
        action: scripted("missing"),
        ..reply(&[2])
    };
    let lines = vec![Some(npc(&[1])), Some(failing), Some(npc(&[]))];
    let mut once = HashSet::new();
    let next = {
        let mut said = Spoken {
            used: std::mem::take(&mut once),
            passed: 0,
        };
        advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(1))
    };
    assert_eq!(next, None);
    assert_eq!(world.lines_spoken, [40]);
}

/// `Advance` (0x007F1910) reads the reply taken with GetLine. A reply that is no line ends the conversation, with
/// no action run and nothing recorded as spoken.
#[test]
fn advance_ends_on_a_reply_get_line_answers_none_for() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let lines = vec![Some(npc(&[1])), None, Some(npc(&[]))];
    let mut once = HashSet::new();
    let next = {
        let mut said = Spoken {
            used: std::mem::take(&mut once),
            passed: 0,
        };
        let next = advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(1));
        once = said.used;
        next
    };
    assert_eq!(next, None);
    assert!(scripts.ran.is_empty());
    assert!(once.is_empty());
}

/// Taking a reply runs its action, then plays the first available NPC line below it; a reply whose script cannot run ends
/// the conversation. The first NPC child whose condition fails is passed to the next (`Advance` 0x007F1910).
#[test]
fn a_reply_leads_to_the_first_available_npc_line_below_it() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let mut blocked = npc(&[]);
    blocked.condition = scripted("no");
    let mut r = reply(&[2, 3]);
    r.action = scripted("yes");
    // 0 the NPC line, 1 the reply, 2 blocked, 3 the line to play.
    let lines = vec![Some(npc(&[1])), Some(r), Some(blocked), Some(npc(&[]))];
    let mut once = HashSet::new();
    let next = {
        let mut said = Spoken {
            used: std::mem::take(&mut once),
            passed: 0,
        };
        let next = advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(1));
        once = said.used;
        next
    };
    assert_eq!(next, Some(3));
    assert_eq!(scripts.ran, ["yes", "no"]);

    let mut bad = reply(&[3]);
    bad.action = scripted("missing");
    let lines = vec![Some(npc(&[1])), Some(bad), None, Some(npc(&[]))];
    assert_eq!(
        {
            let mut said = Spoken {
                used: std::mem::take(&mut once),
                passed: 0,
            };
            advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(1))
        },
        None
    );
}

/// An ambient line takes its first available reply by itself (no player to choose).
#[test]
fn an_ambient_line_takes_its_first_reply_itself() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let mut hidden = reply(&[]);
    hidden.condition = scripted("no");
    let lines = vec![Some(npc(&[1, 2])), Some(hidden), Some(reply(&[3])), Some(npc(&[]))];
    let mut once = HashSet::new();
    let next = {
        let mut said = Spoken {
            used: std::mem::take(&mut once),
            passed: 0,
        };
        advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::ByItself)
    };
    assert_eq!(next, Some(3));
}

/// Scripts that record, as each runs, its name, the game's seen texts and whether each of `watched` is active; `revive`
/// then activates every watched creature. Every script but `missing` runs and answers 1.
#[derive(Default)]
struct Seer {
    watched: Vec<u32>,
    ran: Vec<(String, Vec<u32>, Vec<bool>)>,
}
impl Scripts for Seer {
    fn run(&mut self, world: &mut World, name: &str, _: u32) -> Result<Option<i32>, String> {
        let active = self.watched.iter().map(|&i| world.get(i).unwrap().active).collect();
        self.ran.push((name.to_string(), world.lines_spoken.clone(), active));
        match name {
            "missing" => Err("no such script".into()),
            "revive" => {
                for &i in &self.watched {
                    world.get_mut(i).unwrap().active = true;
                }
                Ok(Some(1))
            }
            _ => Ok(Some(1)),
        }
    }
    fn plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: u32) -> bool {
        false
    }
    fn set_plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: bool, _: u32) {}
    fn release_look_at(&mut self, _: &mut World, _: u32) -> Option<ReleaseShown> {
        None
    }
    fn deliver_now(&mut self, _: &mut World, _: u32, _: crate::scripting::events::EventData) {}
}

/// `Advance` (0x007F1910) applies the current line's switches after it (phase 1, `push 1` at 0x007F1934) before the reply
/// is acted on: its 2 has activated `a` when the reply's action runs, and its 3 (phase 0) has not deactivated `b`.
#[test]
fn advance_0x007f1910_applies_the_current_lines_phase_1_switches_first() {
    let (mut world, _, owner, a, b) = switch_world();
    let mut scripts = Seer {
        watched: vec![a, b],
        ..Seer::default()
    };
    let cur = L {
        children: vec![1],
        ..switching(&[("a", 2), ("b", 3)])
    };
    let r = L {
        action: scripted("look"),
        ..reply(&[2])
    };
    let lines = vec![Some(cur), Some(r), Some(npc(&[]))];
    let next = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut scripts, owner, &lines, &mut said, 0, Answer::Reply(1))
    };
    assert_eq!(next, Some(2));
    assert_eq!(scripts.ran, [("look".to_string(), vec![], vec![true, true])]);
    assert_eq!(actives(&world, &[a, b]), [true, true]);
}

/// `Advance` (0x007F1910) passes only the current line (+0x38) to `ApplyLineActiveSwitches`: the reply's own switches,
/// of either time, switch nothing.
#[test]
fn advance_0x007f1910_applies_none_of_the_replys_switches() {
    let (mut world, _, owner, a, b) = switch_world();
    let mut scripts = Recorder::default();
    let r = L {
        switches: vec![("a".into(), 1), ("a".into(), 2), ("b".into(), 3), ("b".into(), 4)],
        ..reply(&[2])
    };
    let lines = vec![Some(npc(&[1])), Some(r), Some(npc(&[]))];
    let next = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut scripts, owner, &lines, &mut said, 0, Answer::Reply(1))
    };
    assert_eq!(next, Some(2));
    assert_eq!(actives(&world, &[a, b]), [false, true]);
}

/// With no reply in a conversation that is not ambient (`cmp byte [esi+0x35], 0; jz` at 0x007F1947), `Advance`
/// (0x007F1910) searches the current line's own NPC children (0x007F197E): its reply child, though available, is neither
/// marked nor acted on, and the NPC child after it is the answer.
#[test]
fn advance_0x007f1910_no_reply_not_ambient_answers_the_current_lines_npc_child() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let r = L {
        visibility: 1,
        action: scripted("yes"),
        ..reply(&[2])
    };
    let lines = vec![Some(npc(&[1, 3])), Some(r), Some(npc(&[])), Some(npc(&[]))];
    let mut once = HashSet::new();
    let next = {
        let mut said = Spoken {
            used: std::mem::take(&mut once),
            passed: 0,
        };
        let next = advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Continue);
        once = said.used;
        next
    };
    assert_eq!(next, Some(3));
    assert!(scripts.ran.is_empty(), "{:?}", scripts.ran);
    assert!(once.is_empty());
}

/// An ambient `Advance` (0x007F1910) with no reply takes one and starts again (0x007F1974 `jmp 0x007F1920`) with the
/// current line unchanged, so its switches after it apply a second time: `b`, turned off (4), revived by the reply's
/// condition, is off again at the end.
#[test]
fn advance_0x007f1910_ambient_applies_the_current_lines_switches_twice() {
    let (mut world, _, owner, _, b) = switch_world();
    let mut scripts = Seer {
        watched: vec![b],
        ..Seer::default()
    };
    let cur = L {
        children: vec![1],
        ..switching(&[("b", 4)])
    };
    let r = L {
        condition: scripted("revive"),
        ..reply(&[2])
    };
    let lines = vec![Some(cur), Some(r), Some(npc(&[]))];
    let next = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut scripts, owner, &lines, &mut said, 0, Answer::ByItself)
    };
    assert_eq!(next, Some(2));
    assert_eq!(
        scripts.ran,
        [("revive".to_string(), vec![], vec![false])],
        "off once before the reply's condition"
    );
    assert_eq!(actives(&world, &[b]), [false], "and off again after it");
}

/// An ambient `Advance` (0x007F1910) with no reply whose `FirstAvailableReply` finds none answers false (`cmp eax, -1;
/// jz` at 0x007F196D): the reply refused is neither marked nor acted on, and the NPC child is not searched.
#[test]
fn advance_0x007f1910_ambient_with_no_available_reply_answers_false() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let r = L {
        visibility: 1,
        condition: scripted("no"),
        action: scripted("yes"),
        ..reply(&[3])
    };
    let lines = vec![Some(npc(&[1, 2])), Some(r), Some(npc(&[])), Some(npc(&[]))];
    let mut once = HashSet::new();
    let next = {
        let mut said = Spoken {
            used: std::mem::take(&mut once),
            passed: 0,
        };
        let next = advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::ByItself);
        once = said.used;
        next
    };
    assert_eq!(next, None);
    assert_eq!(scripts.ran, ["no"]);
    assert!(once.is_empty());
    assert!(world.lines_spoken.is_empty());
}

/// The reply an ambient `Advance` (0x007F1910) takes itself is spoken as a chosen one is (0x007F1983): marked, its
/// action run with the conversation's ambient flag (+0x35) set in the globals (`RunAction` 0x007EEE00), its NPC child
/// answered. The children's conditions then set the globals again from each child's own line (0x007F04CA), so the
/// action's flag is seen where the reply has no child to search.
#[test]
fn advance_0x007f1910_ambient_marks_and_runs_the_reply_it_takes() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let r = L {
        visibility: 1,
        action: scripted("yes"),
        ..reply(&[2])
    };
    let lines = vec![Some(npc(&[1])), Some(r), Some(npc(&[]))];
    let mut once = HashSet::new();
    let next = {
        let mut said = Spoken {
            used: std::mem::take(&mut once),
            passed: 0,
        };
        let next = advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::ByItself);
        once = said.used;
        next
    };
    assert_eq!(next, Some(2));
    assert_eq!(once, HashSet::from([1]));
    assert_eq!(scripts.ran, ["yes"]);

    let mut world = World::default();
    let r = L {
        action: scripted("yes"),
        ..reply(&[])
    };
    let lines = vec![Some(npc(&[1])), Some(r)];
    let next = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::ByItself)
    };
    assert_eq!(next, None, "no NPC child");
    assert!(
        world.conversation_globals.ambient,
        "the action ran with the conversation's ambient flag"
    );
}

/// A reply taken is recorded as spoken (0x007F1700 for Visibility 2, by its text; 0x007F1640 for Visibility 1, by its
/// index) before its action runs (0x007F1996): the action already sees the game's mark.
#[test]
fn advance_0x007f1910_marks_the_reply_before_its_action() {
    for visibility in [1, 2] {
        let mut world = World::default();
        let mut scripts = Seer::default();
        let r = L {
            visibility,
            text: 40,
            action: scripted("look"),
            ..reply(&[2])
        };
        let lines = vec![Some(npc(&[1])), Some(r), Some(npc(&[]))];
        let mut once = HashSet::new();
        let next = {
            let mut said = Spoken {
                used: std::mem::take(&mut once),
                passed: 0,
            };
            let next = advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(1));
            once = said.used;
            next
        };
        assert_eq!(next, Some(2), "visibility {visibility}");
        if visibility == 2 {
            assert_eq!(scripts.ran, [("look".to_string(), vec![40], vec![])]);
            assert!(once.is_empty());
        } else {
            assert_eq!(scripts.ran, [("look".to_string(), vec![], vec![])]);
            assert_eq!(once, HashSet::from([1]));
            assert!(world.lines_spoken.is_empty());
        }
    }
}

/// A reply whose action cannot be run answers false at once (`test al, al; jz` at 0x007F199B): its NPC children are not
/// searched, so no condition of theirs runs.
#[test]
fn advance_0x007f1910_a_failed_action_searches_no_child() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let r = L {
        action: scripted("missing"),
        ..reply(&[2])
    };
    let lines = vec![Some(npc(&[1])), Some(r), Some(npc_if("yes"))];
    let next = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(1))
    };
    assert_eq!(next, None);
    assert_eq!(scripts.ran, ["missing"]);
}

/// A reply whose action ran but none of whose NPC children is available answers false (`cmp eax, -1; jz` at
/// 0x007F19BE), after its action has run.
#[test]
fn advance_0x007f1910_no_available_npc_child_answers_false() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let r = L {
        action: scripted("yes"),
        ..reply(&[2])
    };
    let lines = vec![Some(npc(&[1])), Some(r), Some(npc_if("no"))];
    let next = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(1))
    };
    assert_eq!(next, None);
    assert_eq!(scripts.ran, ["yes", "no"]);
}

/// A line's switches act at their time and reach inactive objects (the line's start or its end).
#[test]
fn switches_act_at_their_time() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let a = world.add(ObjectType::Creature, "guard", "g", area, Vec3::ZERO);
    world.get_mut(a).unwrap().active = false;
    let l = L {
        switches: vec![("guard".into(), 2), ("guard".into(), 3)],
        ..L::default()
    };
    switch(&mut world, a, &l, false);
    assert!(world.get(a).unwrap().active, "2: activated after the line");
    switch(&mut world, a, &l, true);
    assert!(!world.get(a).unwrap().active, "3: deactivated at its start");
}

/// A switch's value (GetLineActiveValueTag 0x007EFF80, the whole dword, 0 for an entry without one) acts only when it is
/// exactly 1..4 (0x007F0703..0x007F0767): 0, a value past 16 bits whose low half is 3 (off at the start) or 4 (off after),
/// a negative one and 5 switch nothing at either time.
#[test]
fn get_line_active_value_tag_0x007eff80_only_an_exact_value_acts() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let a = world.add(ObjectType::Creature, "guard", "g", area, Vec3::ZERO);
    let l = L {
        switches: [0, 0x0001_0003, 0x0001_0004, -1, 5]
            .into_iter()
            .map(|v| ("guard".to_string(), v))
            .collect(),
        ..L::default()
    };
    for at_start in [true, false] {
        switch(&mut world, a, &l, at_start);
        assert!(world.get(a).unwrap().active, "at_start {at_start}: still active");
    }
}

/// The replies offered: the worded ones, the first empty one alone as the "continue" where none has text (or the line's
/// own -1 where it has no reply), an ambient conversation's all, the fast path first, six at most.
#[test]
fn replies_are_offered_worded_fast_first_and_six_at_most() {
    let info = |i: u32| (i != 0 && i != 3, i == 4);
    assert_eq!(
        offered_replies(&[0, 1, 2], false, info),
        [1, 2],
        "empty ones go where any has text"
    );
    assert_eq!(
        offered_replies(&[0], false, info),
        [0],
        "a lone empty reply is the continue"
    );
    assert_eq!(
        offered_replies(&[0, 3], false, info),
        [0],
        "several empty replies offer the first alone (0x007F1AA0)"
    );
    assert_eq!(
        offered_replies(&[], false, info),
        [NO_REPLY],
        "a line with no reply offers the empty continue, -1"
    );
    assert_eq!(
        offered_replies(&[0, 3], true, info),
        [0, 3],
        "an ambient conversation keeps every reply whatever its text"
    );
    assert_eq!(offered_replies(&[], true, info), [NO_REPLY]);
    assert_eq!(
        offered_replies(&[1, 2, 4], false, info),
        [4, 1, 2],
        "fast path to the top"
    );
}

/// `ShowResponses` (0x00690B70): the first reply whose FastPath is set is added first (0x00690D0D), the rest after it in
/// the order given (the second loop skips only its index, 0x00690E00); a second FastPath reply keeps its place.
#[test]
fn show_responses_0x00690b70_puts_the_first_fast_path_reply_on_top() {
    let info = |i: u32| (true, i == 3 || i == 5);
    assert_eq!(offered_replies(&[1, 2, 3, 4, 5], false, info), [3, 1, 2, 4, 5]);
}

/// `ShowResponses` (0x00690B70) calls `AddResponse` once for every entry it is given (0x00690E2A), with no cap: nine
/// replies are all offered.
#[test]
fn show_responses_0x00690b70_offers_every_reply() {
    let many: Vec<u32> = (1..=9).collect();
    assert_eq!(offered_replies(&many, false, |_| (true, false)), many);
}

/// `ShowResponses` (0x00690B70): with no FastPath reply the first loop runs out (0x00690CC8 to 0x00690DEE) and the replies
/// are added in the order given.
#[test]
fn show_responses_0x00690b70_keeps_the_order_without_a_fast_path() {
    assert_eq!(offered_replies(&[4, 2, 7], false, |_| (true, false)), [4, 2, 7]);
}

/// `ShowResponses` (0x00690B70): +0x1B4 is the flag passed in (OfferReplies: the line's NoVOIngame), cleared where the
/// dialog's cut player runs on past its voice (+0x11C, PlayUntilVo, 0 at 0x00690BB4); no cut player leaves it as passed.
#[test]
fn show_responses_0x00690b70_shows_continue_unless_the_cut_runs_past_its_voice() {
    assert!(continue_waits_for_click(true, None));
    assert!(continue_waits_for_click(true, Some(true)));
    assert!(!continue_waits_for_click(true, Some(false)));
    assert!(!continue_waits_for_click(false, None));
    assert!(!continue_waits_for_click(false, Some(true)));
}

/// `ShowResponses` (0x00690B70): a lone -1 (a line with no reply, OfferReplies' empty continue) stops the FastPath search
/// at once (0x00690BF5) and is added as the one response by the second loop.
#[test]
fn show_responses_0x00690b70_offers_a_lone_continue_as_it_is() {
    assert_eq!(offered_replies(&[], false, |_| (false, true)), [NO_REPLY]);
}

/// A blank NPC line is passed over; a blank one with a cutscene is not; an ambient one goes on its text alone.
#[test]
fn a_blank_line_is_passed_over_unless_it_plays_a_cut() {
    let plain = npc(&[]);
    assert!(passed_over(true, &plain));
    assert!(!passed_over(false, &plain));
    assert!(!passed_over(true, &reply(&[])));
    let ambient = L {
        ambient: true,
        ..npc(&[])
    };
    assert!(passed_over(true, &ambient) && !passed_over(false, &ambient));
}

/// OWNER and no tag are the conversation's owner; a tag is its active object, the owner when there is none.
#[test]
fn a_speaker_is_the_owner_the_leader_or_the_tags_active_object() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let guard = world.add(ObjectType::Creature, "guard", "g", area, Vec3::ZERO);
    assert_eq!(speaker_of(&world, owner, ""), owner);
    assert_eq!(speaker_of(&world, owner, "OWNER"), owner);
    assert_eq!(
        speaker_of(&world, owner, "PLAYER"),
        crate::game::party::membership::leader(&world)
    );
    assert_eq!(speaker_of(&world, owner, "guard"), guard);
    world.get_mut(guard).unwrap().active = false;
    assert_eq!(speaker_of(&world, owner, "guard"), owner);
}

/// The speaker is what the line's tag resolves to (ResolveObjectTag 0x007F2D80 at 0x007F0299, against the owner read
/// at 0x007F0282): OWNER the owner, PLAYER the party's leader, a plain tag its object.
#[test]
fn line_speaker_0x007f0210_is_the_tags_resolved_object() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let guard = world.add(ObjectType::Creature, "guard", "g", area, Vec3::ZERO);
    assert_eq!(speaker_of(&world, owner, "OWNER"), owner);
    assert_eq!(
        speaker_of(&world, owner, "PLAYER"),
        crate::game::party::membership::leader(&world)
    );
    assert_eq!(speaker_of(&world, owner, "guard"), guard);
    assert_eq!(
        speaker_of(&world, owner, "guard"),
        resolve_object_tag(&world, "guard", owner, false).unwrap()
    );
}

/// Inactive objects are passed over (includeInactive 0 pushed at 0x007F0289), unlike a switch's resolution (1 at
/// 0x007F06B6): the inactive guard is no speaker, though a switch would reach it.
#[test]
fn line_speaker_0x007f0210_passes_over_inactive_objects() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let guard = world.add(ObjectType::Creature, "guard", "g", area, Vec3::new(1.0, 0.0, 0.0));
    world.get_mut(guard).unwrap().active = false;
    assert_eq!(speaker_of(&world, owner, "guard"), owner);
    assert_eq!(resolve_object_tag(&world, "guard", owner, true), Some(guard));
    let other = world.add(ObjectType::Creature, "guard", "g", area, Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(
        speaker_of(&world, owner, "guard"),
        other,
        "the nearer guard is inactive: the active one speaks"
    );
}

/// A tag that resolves to none (-1, `CMP EDI,-1` at 0x007F02B4) gives the owner (`MOV EAX,[ESI+0x28]` at 0x007F02B9).
#[test]
fn line_speaker_0x007f0210_a_tag_found_by_none_is_the_owner() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    assert_eq!(resolve_object_tag(&world, "nobody", owner, false), None);
    assert_eq!(speaker_of(&world, owner, "nobody"), owner);
}

/// No tag is the empty string (0x00ADEF14 at 0x007F0244), which resolves to none: the owner speaks.
#[test]
fn line_speaker_0x007f0210_no_tag_is_the_owner() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let _unnamed = world.add(ObjectType::Creature, "", "u", area, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(speaker_of(&world, owner, ""), owner);
}

/// The listener is what the line's tag resolves to (ResolveObjectTag 0x007F2D80 at 0x007F0379) against the owner (+0x28
/// at 0x007F0362), not the other party: OWNER the owner, PLAYER the leader, a plain tag its object nearest the owner.
#[test]
fn line_listener_0x007f02f0_is_the_tags_object_resolved_against_the_owner() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let other = world.add(ObjectType::Creature, "p", "p", area, Vec3::new(10.0, 0.0, 0.0));
    let near_owner = world.add(ObjectType::Creature, "guard", "g", area, Vec3::new(1.0, 0.0, 0.0));
    let _near_other = world.add(ObjectType::Creature, "guard", "g", area, Vec3::new(9.0, 0.0, 0.0));
    assert_eq!(listener_of(&world, owner, "OWNER", other), owner);
    assert_eq!(
        listener_of(&world, owner, PLAYER_TAG, other),
        crate::game::party::membership::leader(&world)
    );
    assert_eq!(listener_of(&world, owner, "guard", other), near_owner);
}

/// Inactive objects are passed over (includeInactive 0 pushed at 0x007F0369): an inactive object of the tag is no
/// listener, the other party listens.
#[test]
fn line_listener_0x007f02f0_passes_over_inactive_objects() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let other = world.add(ObjectType::Creature, "p", "p", area, Vec3::new(10.0, 0.0, 0.0));
    let guard = world.add(ObjectType::Creature, "guard", "g", area, Vec3::new(1.0, 0.0, 0.0));
    world.get_mut(guard).unwrap().active = false;
    assert_eq!(listener_of(&world, owner, "guard", other), other);
}

/// A tag that resolves to none (-1, 0x007F0394) gives the other party (+0x2C at 0x007F0399), where a speaker's gives the
/// owner (+0x28, LineSpeaker 0x007F02B9).
#[test]
fn line_listener_0x007f02f0_a_tag_found_by_none_is_the_other_party_not_the_owner() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let other = world.add(ObjectType::Creature, "p", "p", area, Vec3::new(10.0, 0.0, 0.0));
    assert_eq!(listener_of(&world, owner, "nobody", other), other);
    assert_eq!(speaker_of(&world, owner, "nobody"), owner);
}

/// No tag is the empty string (0x00ADEF14 at 0x007F0324), which resolves to none: the other party listens.
#[test]
fn line_listener_0x007f02f0_no_tag_is_the_other_party() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let other = world.add(ObjectType::Creature, "p", "p", area, Vec3::new(10.0, 0.0, 0.0));
    let _unnamed = world.add(ObjectType::Creature, "", "u", area, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(listener_of(&world, owner, "", other), other);
}

/// With no other party (-1, as Conversation::Conversation leaves +0x2C at 0x007F18A0) and no tag that resolves, the
/// listener is none.
#[test]
fn line_listener_0x007f02f0_no_other_party_and_no_tag_is_none() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    assert_eq!(
        listener_of(&world, owner, "", crate::scripting::value::OBJECT_INVALID),
        crate::scripting::value::OBJECT_INVALID
    );
}

/// ResolveObjectTag (0x007F2D80) and FindNearestByTag (0x006973B0): a tag shared by several creatures names the one nearest
/// the owner (0x00697613) in the owner's area (0x00697556 `cmp esi, eax; jnz`), compared exactly (0x00697580); an owner that
/// is not a creature measures from the party's leader.
#[test]
fn a_tag_names_the_nearest_of_its_creatures_in_the_owners_area() {
    let mut world = World::default();
    let module = world.module();
    let here = world.add(ObjectType::Area, "here", "here", module, Vec3::ZERO);
    let there = world.add(ObjectType::Area, "there", "there", module, Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", here, Vec3::ZERO);
    let _far = world.add(ObjectType::Creature, "guard", "g", here, Vec3::new(9.0, 0.0, 0.0));
    let near = world.add(ObjectType::Creature, "guard", "g", here, Vec3::new(2.0, 0.0, 0.0));
    let _elsewhere = world.add(ObjectType::Creature, "guard", "g", there, Vec3::new(0.5, 0.0, 0.0));
    assert_eq!(resolve_object_tag(&world, "guard", owner, false), Some(near));
    assert_eq!(
        resolve_object_tag(&world, "GUARD", owner, false),
        None,
        "compared exactly"
    );
    assert_eq!(
        speaker_of(&world, owner, "owner"),
        owner,
        "'owner' is a tag, found by none"
    );
    // A placeable owner: measured from the leader, in the leader's area.
    let sign = world.add(ObjectType::Placeable, "sign", "sign", here, Vec3::new(9.0, 0.0, 0.0));
    let leader = crate::game::party::membership::leader(&world);
    if let Some(l) = world.get_mut(leader) {
        l.area = here;
        l.position = Vec3::new(1.5, 0.0, 0.0);
    }
    assert_eq!(resolve_object_tag(&world, "guard", sign, false), Some(near));
}

/// ResolveObjectTag's HENCH forms (0x007F2D80): `HENCH:<tag>` is a party member from the second on with that tag,
/// `HENCHMAN_<n>` the member at that index of the active party (+0x234), where they fell back to the owner before.
#[test]
fn hench_tags_name_party_members() {
    let mut world = World::default();
    let owner = world.add(ObjectType::Creature, "o", "o", 0, Vec3::ZERO);
    let alistair = world.add(
        ObjectType::Creature,
        "gen00fl_alistair",
        "a",
        0,
        Vec3::new(50.0, 0.0, 0.0),
    );
    crate::game::party::membership::set_follower_state(&mut world, alistair, crate::game::party::membership::ACTIVE);
    let party = crate::game::party::membership::members(&world);
    assert_eq!(party.len(), 2);
    assert_eq!(speaker_of(&world, owner, "HENCH:gen00fl_alistair"), alistair);
    assert_eq!(speaker_of(&world, owner, "HENCHMAN_1"), party[1]);
    assert_eq!(speaker_of(&world, owner, "HENCHMAN_0"), party[0]);
    assert_eq!(
        speaker_of(&world, owner, "HENCHMAN_7"),
        owner,
        "past the party: none, so the owner"
    );
    // The index is read as wcstol(.., 0) reads it (0x004C0950): its base from its digits.
    assert_eq!(speaker_of(&world, owner, "HENCHMAN_0x1"), party[1]);
    assert_eq!(
        (string_to_int(" 010"), string_to_int("-12z"), string_to_int("x")),
        (8, -12, 0)
    );
    // The leader at index 0 is passed over by the tag form.
    let leader_tag = world.get(party[0]).map(|o| o.tag.clone()).unwrap_or_default();
    assert_eq!(speaker_of(&world, owner, &format!("HENCH:{leader_tag}")), owner);
}

/// A world for `ECString::StartsWith` (0x004C2E50) as ResolveObjectTag calls it (0x007F2E11, `HENCH`, 5): an owner, one
/// follower in the active party, and a creature beside the owner carrying each of `decoys` as its tag, which the
/// resolver's last branch finds when the tag is not taken as a party member's. Answers (world, owner, follower, decoys).
fn starts_with_world(decoys: &[&str]) -> (World, u32, u32, Vec<u32>) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let follower = world.add(ObjectType::Creature, "follower", "f", area, Vec3::new(50.0, 0.0, 0.0));
    crate::game::party::membership::set_follower_state(&mut world, follower, crate::game::party::membership::ACTIVE);
    let ids = decoys
        .iter()
        .map(|tag| world.add(ObjectType::Creature, tag, "d", area, Vec3::new(1.0, 0.0, 0.0)))
        .collect();
    (world, owner, follower, ids)
}

/// StartsWith (0x004C2E50): a string at least n long whose first n units are s's answers true (compare at 0x004C2F33,
/// `setz` at 0x004C2F3A), so a ten-unit tag beginning `HENCH` is a party member's, not the creature carrying that tag.
#[test]
fn starts_with_0x004c2e50_is_true_for_the_prefix() {
    let (world, owner, follower, decoys) = starts_with_world(&["HENCHMAN_1"]);
    assert_eq!(crate::game::party::membership::members(&world)[1], follower);
    let found = resolve_object_tag(&world, "HENCHMAN_1", owner, false);
    assert_eq!(found, Some(follower));
    assert_ne!(found, Some(decoys[0]));
    assert_eq!(
        resolve_object_tag(&world, "HENCH:follower", owner, false),
        Some(follower)
    );
}

/// The resolver's index (0x007F2F11): non-zero, it is the member's place (0x007F2F15 jumps past the
/// digits' substr and StringToInt); 0, as a conversation's line gives it, parses them. The `:` form and an ordinary tag do not look at it.
#[test]
fn resolve_object_tag_0x007f2d80_takes_a_non_zero_index_over_the_tags_digits() {
    let (world, owner, follower, decoys) = starts_with_world(&["guard"]);
    assert_eq!(
        resolve_object_tag_at(&world, "HENCHMAN_7", owner, false, 1),
        Some(follower)
    );
    assert_eq!(resolve_object_tag_at(&world, "HENCHMAN_7", owner, false, 0), None);
    assert_eq!(resolve_object_tag(&world, "HENCHMAN_7", owner, false), None);
    // Past the party's end (the hero and the follower), and the owner at the place.
    assert_eq!(resolve_object_tag_at(&world, "HENCHMAN_1", owner, false, 2), None);
    assert_eq!(resolve_object_tag_at(&world, "HENCHMAN_7", follower, false, 1), None);
    assert_eq!(
        resolve_object_tag_at(&world, "HENCH:follower", owner, false, 5),
        Some(follower)
    );
    assert_eq!(resolve_object_tag_at(&world, "guard", owner, false, 1), Some(decoys[0]));
}

/// StartsWith (0x004C2E50): one unit of the first n differing answers false (the compare's result not zero, 0x004C2F38),
/// whichever unit it is: the tag is then an object's, found nearest the owner.
#[test]
fn starts_with_0x004c2e50_is_false_where_a_unit_of_the_prefix_differs() {
    let tags = ["XENCHMAN_1", "HENCXMAN_1", "HENXHMAN_1"];
    let (world, owner, _, decoys) = starts_with_world(&tags);
    for (tag, decoy) in tags.iter().zip(&decoys) {
        assert_eq!(resolve_object_tag(&world, tag, owner, false), Some(*decoy), "{tag}");
    }
}

/// StartsWith (0x004C2E50) compares units (`std::wstring::compare` 0x00414170), exact in case.
#[test]
fn starts_with_0x004c2e50_is_exact_in_case() {
    let tags = ["henchman_1", "Henchman_1", "HENCh_follower"];
    let (world, owner, _, decoys) = starts_with_world(&tags);
    for (tag, decoy) in tags.iter().zip(&decoys) {
        assert_eq!(resolve_object_tag(&world, tag, owner, false), Some(*decoy), "{tag}");
    }
}

/// StartsWith (0x004C2E50) compares from offset 0 only (`push ebx`, zero, at 0x004C2F30): `HENCH` later in the string
/// is not a match.
#[test]
fn starts_with_0x004c2e50_looks_only_at_the_start() {
    let tags = ["_HENCHMAN_1", "MAN_HENCH_1"];
    let (world, owner, _, decoys) = starts_with_world(&tags);
    for (tag, decoy) in tags.iter().zip(&decoys) {
        assert_eq!(resolve_object_tag(&world, tag, owner, false), Some(*decoy), "{tag}");
    }
}

/// StartsWith (0x004C2E50): a string shorter than n and not s's length answers false (0x004C2EB1 `jnz`), so a proper
/// prefix of `HENCH` is not a match; ResolveObjectTag never asks it of one (0x007F2DFF `cmp eax, 9; jbe`), the tag an
/// object's either way.
#[test]
fn starts_with_0x004c2e50_is_false_for_a_string_shorter_than_the_prefix() {
    let tags = ["HENC", "H"];
    let (world, owner, _, decoys) = starts_with_world(&tags);
    for (tag, decoy) in tags.iter().zip(&decoys) {
        assert_eq!(resolve_object_tag(&world, tag, owner, false), Some(*decoy), "{tag}");
    }
}

/// ResolveObjectTag (0x007F2D80) asks StartsWith only of a tag of ten units or more (0x007F2DFF `cmp eax, 9; jbe`): a
/// nine-unit tag beginning `HENCH` is an object's tag, a ten-unit one a party member's.
#[test]
fn a_hench_tag_under_ten_units_is_an_objects_tag() {
    let tags = ["HENCHMAN1", "HENCHMAN_1"];
    let (world, owner, follower, decoys) = starts_with_world(&tags);
    assert_eq!(resolve_object_tag(&world, "HENCHMAN1", owner, false), Some(decoys[0]));
    assert_eq!(resolve_object_tag(&world, "HENCHMAN_1", owner, false), Some(follower));
}

/// `OWNER` (0x007F2DBF, then `mov eax, [esp+0x50]` at 0x007F2DC8) answers the owner given, whatever it is: a placeable
/// owner, or the -1 of no owner, and never a creature tagged `OWNER`.
#[test]
fn resolve_object_tag_0x007f2d80_owner_answers_the_owner_given() {
    let (mut world, _, _, decoys) = starts_with_world(&["OWNER"]);
    let area = world.get(decoys[0]).unwrap().area;
    let sign = world.add(ObjectType::Placeable, "sign", "s", area, Vec3::ZERO);
    assert_eq!(resolve_object_tag(&world, "OWNER", sign, false), Some(sign));
    assert_eq!(
        resolve_object_tag(&world, "OWNER", crate::scripting::value::OBJECT_INVALID, false),
        Some(crate::scripting::value::OBJECT_INVALID)
    );
}

/// `PLAYER` (0x007F2DD8) answers the party's leader (party +0x1E8 at 0x007F2DEC), not a creature tagged `PLAYER` nearer
/// the owner.
#[test]
fn resolve_object_tag_0x007f2d80_player_answers_the_leader() {
    let (world, owner, _, decoys) = starts_with_world(&[PLAYER_TAG]);
    let leader = crate::game::party::membership::leader(&world);
    assert_ne!(leader, decoys[0]);
    assert_eq!(resolve_object_tag(&world, PLAYER_TAG, owner, false), Some(leader));
}

/// `HENCH:<tag>` (0x007F2E70..0x007F2EB3) does not compare the member with the owner: the owner's own tag finds it.
#[test]
fn resolve_object_tag_0x007f2d80_the_tag_form_does_not_pass_over_the_owner() {
    let (world, _, follower, _) = starts_with_world(&[]);
    assert_eq!(
        resolve_object_tag(&world, "HENCH:follower", follower, false),
        Some(follower)
    );
}

/// `HENCH:<tag>` with no member of that tag answers none (0x007F2EDA to `or eax, -1` at 0x007F2EF1), not an object of
/// the tag found by nearness.
#[test]
fn resolve_object_tag_0x007f2d80_the_tag_form_with_no_member_is_none() {
    let (world, owner, _, _) = starts_with_world(&["stranger"]);
    assert_eq!(resolve_object_tag(&world, "HENCH:stranger", owner, false), None);
}

/// The index form's number is compared unsigned with the party's size (`cmp eax, edi; jbe` at 0x007F2F56): a negative
/// number is past the end, none, not a place counted from the back.
#[test]
fn resolve_object_tag_0x007f2d80_a_negative_place_is_none() {
    let (world, owner, _, _) = starts_with_world(&["HENCHMAN_-1"]);
    assert_eq!(resolve_object_tag(&world, "HENCHMAN_-1", owner, false), None);
}

/// The last branch measures from the owner only where it is a creature, else from the leader (0x007F2F9C, 0x007F2FC2),
/// and with neither a creature it answers none (`jz 0x007F2EF1` at 0x007F2FC9), the tag's object notwithstanding.
#[test]
fn resolve_object_tag_0x007f2d80_with_no_creature_to_measure_from_is_none() {
    let (mut world, _, _, decoys) = starts_with_world(&["guard"]);
    let area = world.get(decoys[0]).unwrap().area;
    let sign = world.add(ObjectType::Placeable, "sign", "s", area, Vec3::ZERO);
    let leader = crate::game::party::membership::leader(&world);
    world.get_mut(leader).unwrap().area = area;
    assert_eq!(resolve_object_tag(&world, "guard", sign, false), Some(decoys[0]));
    world.get_mut(leader).unwrap().kind = ObjectType::Placeable;
    assert_eq!(resolve_object_tag(&world, "guard", sign, false), None);
}

/// includeInactive is handed to FindNearestByTag (`push [esp+0x54]` at 0x007F2FDA): an inactive creature of the tag is
/// found with it, passed over without it.
#[test]
fn resolve_object_tag_0x007f2d80_passes_include_inactive_on() {
    let (mut world, owner, _, decoys) = starts_with_world(&["guard"]);
    world.get_mut(decoys[0]).unwrap().active = false;
    assert_eq!(resolve_object_tag(&world, "guard", owner, false), None);
    assert_eq!(resolve_object_tag(&world, "guard", owner, true), Some(decoys[0]));
}

/// ApplyLineActiveSwitches (0x007F0620): only a creature is switched (0x007F06EE `test esi, esi; jz skip` after
/// GetCreatureById), found through the resolver with inactive ones.
#[test]
fn a_switch_acts_on_creatures_only() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let chest = world.add(ObjectType::Placeable, "chest", "c", area, Vec3::new(1.0, 0.0, 0.0));
    let l = L {
        switches: vec![("chest".into(), 3)],
        ..L::default()
    };
    switch(&mut world, owner, &l, true);
    assert!(world.get(chest).unwrap().active, "a placeable is not switched");
}

/// A world with an area, the conversation's owner `o` and the creatures `a` (inactive) and `b` (active): (world, area,
/// owner, a, b).
fn switch_world() -> (World, u32, u32, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::new(1.0, 0.0, 0.0));
    let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::new(2.0, 0.0, 0.0));
    world.get_mut(a).unwrap().active = false;
    (world, area, owner, a, b)
}

/// A line with the switches `switches`.
fn switching(switches: &[(&str, i32)]) -> L {
    L {
        switches: switches.iter().map(|&(t, v)| (t.to_string(), v)).collect(),
        ..L::default()
    }
}

/// Whether each of `ids` is active.
fn actives(world: &World, ids: &[u32]) -> Vec<bool> {
    ids.iter().map(|&i| world.get(i).unwrap().active).collect()
}

/// `ApplyLineActiveSwitches` (0x007F0620) at phase 0 (the line's start): 1 activates (0x007F0703 to `PUSH 1` at
/// 0x007F0769) and 3 deactivates (0x007F0708, `PUSH 0` at 0x007F070D); 2 and 4 wait for the line's end.
#[test]
fn apply_line_active_switches_0x007f0620_at_the_start_one_and_three_act() {
    let (mut world, _, owner, a, b) = switch_world();
    switch(&mut world, owner, &switching(&[("a", 1), ("b", 3)]), true);
    assert_eq!(actives(&world, &[a, b]), [true, false]);
    let (mut world, _, owner, a, b) = switch_world();
    switch(&mut world, owner, &switching(&[("a", 2), ("b", 4)]), true);
    assert_eq!(
        actives(&world, &[a, b]),
        [false, true],
        "2 and 4 do nothing at the start"
    );
}

/// At phase 1 (after the line, 0x007F075A): 2 activates (0x007F075F) and 4 deactivates (0x007F0764); 1 and 3 belong to
/// the start.
#[test]
fn apply_line_active_switches_0x007f0620_after_the_line_two_and_four_act() {
    let (mut world, _, owner, a, b) = switch_world();
    switch(&mut world, owner, &switching(&[("a", 2), ("b", 4)]), false);
    assert_eq!(actives(&world, &[a, b]), [true, false]);
    let (mut world, _, owner, a, b) = switch_world();
    switch(&mut world, owner, &switching(&[("a", 1), ("b", 3)]), false);
    assert_eq!(
        actives(&world, &[a, b]),
        [false, true],
        "1 and 3 do nothing after the line"
    );
}

/// Any other value falls to the skip (`JNZ 0x007F071B` at 0x007F070B): 0, 5, -1 and values past 16 bits whose low half
/// is 1..4 switch nothing at either time.
#[test]
fn apply_line_active_switches_0x007f0620_other_values_switch_nothing() {
    for value in [0, 5, -1, 0x0001_0001, 0x0001_0002, 0x0001_0003, 0x0001_0004] {
        for at_start in [true, false] {
            let (mut world, _, owner, a, b) = switch_world();
            switch(&mut world, owner, &switching(&[("a", value), ("b", value)]), at_start);
            assert_eq!(
                actives(&world, &[a, b]),
                [false, true],
                "value {value} at_start {at_start}"
            );
        }
    }
}

/// The tag is resolved with includeInactive 1 (`PUSH 0x1` at 0x007F06B6): an inactive creature is found, and switched
/// on; of two of the tag, the one nearer the owner.
#[test]
fn apply_line_active_switches_0x007f0620_finds_an_inactive_creature() {
    let (mut world, area, owner, a, _) = switch_world();
    let far = world.add(ObjectType::Creature, "a", "far", area, Vec3::new(9.0, 0.0, 0.0));
    world.get_mut(far).unwrap().active = false;
    switch(&mut world, owner, &switching(&[("a", 1)]), true);
    assert_eq!(actives(&world, &[a, far]), [true, false]);
}

/// A tag that resolves to nothing (0x007F06DB `cmp esi, -1; jz`) or to an object that is no creature (GetCreatureById
/// 0x005D58C0 null, 0x007F06EE `jz`) is skipped to the loop's next index (0x007F071B): the switches after it still act.
#[test]
fn apply_line_active_switches_0x007f0620_an_unresolved_tag_skips_to_the_next() {
    let (mut world, area, owner, a, b) = switch_world();
    let chest = world.add(ObjectType::Placeable, "chest", "c", area, Vec3::new(3.0, 0.0, 0.0));
    let l = switching(&[("nobody", 3), ("chest", 3), ("a", 1), ("b", 3)]);
    switch(&mut world, owner, &l, true);
    assert_eq!(actives(&world, &[chest, a, b]), [true, true, false]);
}

/// The switch is the creature's own SetActive (slot 0x140 at 0x007F0719, `CCCreature::SetActive` 0x006B5D90): a member
/// of the active party is not deactivated (`IsInParty` 0x00631830), and a deactivation clears the creature's waiting
/// commands that are not static (`ClearAllCommands(1, 1)` in `CCObject::SetActive` 0x00698CD0).
#[test]
fn apply_line_active_switches_0x007f0620_switches_through_the_creatures_set_active() {
    let (mut world, area, owner, _, b) = switch_world();
    let member = world.add(ObjectType::Creature, "m", "m", area, Vec3::new(4.0, 0.0, 0.0));
    crate::game::party::membership::set_follower_state(&mut world, member, crate::game::party::membership::ACTIVE);
    world
        .get_mut(b)
        .unwrap()
        .commands
        .push_back(crate::game::commands::CommandData {
            is_static: false,
            ..crate::game::commands::CommandData::default()
        });
    switch(&mut world, owner, &switching(&[("m", 3), ("b", 3)]), true);
    assert_eq!(actives(&world, &[member, b]), [true, false]);
    assert!(
        world.get(b).unwrap().commands.is_empty(),
        "the deactivated creature's commands cleared"
    );
}

/// The switches go by index from 0 to `GetLineActiveCount` (0x007EFE90; `add edi, 1; cmp edi, [esp+0x14]; jc` at
/// 0x007F072C): of two switches of one creature at one time, the later one decides.
#[test]
fn apply_line_active_switches_0x007f0620_applies_switches_in_order() {
    let (mut world, _, owner, a, _) = switch_world();
    switch(&mut world, owner, &switching(&[("a", 3), ("a", 1)]), true);
    assert_eq!(actives(&world, &[a]), [true]);
    switch(&mut world, owner, &switching(&[("a", 1), ("a", 3)]), true);
    assert_eq!(actives(&world, &[a]), [false]);
}

/// A line with no switches does nothing (`JBE 0x007F0739` at 0x007F066F), at either time.
#[test]
fn apply_line_active_switches_0x007f0620_no_switches_change_nothing() {
    for at_start in [true, false] {
        let (mut world, _, owner, a, b) = switch_world();
        switch(&mut world, owner, &switching(&[]), at_start);
        assert_eq!(actives(&world, &[a, b]), [false, true], "at_start {at_start}");
    }
}

/// Activating a creature that is active with a deactivation pending only takes the pending mark back (the creature's
/// slot 0x140 at 0x007F0719: `CCCreature::SetActive` 0x006B5DCB..0x006B5DDD, +0x421 cleared and the call returns): it
/// stays active and its commands stay.
#[test]
fn apply_line_active_switches_0x007f0620_activating_takes_a_pending_deactivation_back() {
    let (mut world, _, owner, _, b) = switch_world();
    let o = world.get_mut(b).unwrap();
    o.deactivating = true;
    o.commands.push_back(crate::game::commands::CommandData::default());
    switch(&mut world, owner, &switching(&[("b", 1)]), true);
    let o = world.get(b).unwrap();
    assert!(o.active && !o.deactivating, "active, the pending deactivation gone");
    assert_eq!(o.commands.len(), 1, "its commands are left");
}

/// PlotConditionHolds (0x007EF090) asks GetPlotFlag for a flag of -1 as for any other; Advance (0x007F1910) applies none of
/// the reply's own switches.
#[test]
fn a_flag_of_minus_one_is_asked_and_a_reply_switches_nothing() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    scripts.flags.push(("p".into(), -1, true));
    let l = L {
        condition: C {
            plot: "p".into(),
            flag: -1,
            test: 0,
            ..C::default()
        },
        ..L::default()
    };
    assert!(
        !plot_holds(&mut world, &mut scripts, 0, &l),
        "the plot's answer decides"
    );
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let guard = world.add(ObjectType::Creature, "guard", "g", area, Vec3::ZERO);
    let mut r = reply(&[2]);
    r.switches = vec![("guard".into(), 3), ("guard".into(), 4)];
    let lines = vec![Some(npc(&[1])), Some(r), Some(npc(&[]))];
    let next = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut scripts, owner, &lines, &mut said, 0, Answer::Reply(1))
    };
    assert_eq!(next, Some(2));
    assert!(world.get(guard).unwrap().active);
}

/// An NPC line whose plot condition fails (its flag tested set, and no flag set in the [`Recorder`]).
fn failing_npc() -> L {
    L {
        condition: C {
            plot: "p".into(),
            flag: 1,
            test: 1,
            ..C::default()
        },
        ..L::default()
    }
}

/// `LineChildCount` (0x007EF5B0) is the children list's count (0x007EF5FC), and `Advance` (0x007F1910) searches that
/// many: the reply's last child is reached when the ones before it fail.
#[test]
fn line_child_count_0x007ef5b0_every_child_is_searched() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let lines = vec![
        Some(npc(&[4])),
        Some(failing_npc()),
        Some(failing_npc()),
        Some(npc(&[])),
        Some(reply(&[1, 2, 3])),
    ];
    let next = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(4))
    };
    assert_eq!(next, Some(3));
}

/// `LineChildCount` (0x007EF5B0): a line with no children list counts 0 (0x007EF5F1, 0x007EF5FA), so `Advance` finds
/// no line under it, from a reply or from the NPC line itself.
#[test]
fn line_child_count_0x007ef5b0_no_children_is_no_next_line() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let lines = vec![Some(npc(&[1])), Some(reply(&[]))];
    let next = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(1))
    };
    assert_eq!(next, None);
    let lines = vec![Some(npc(&[]))];
    let next = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Continue)
    };
    assert_eq!(next, None);
}

/// `LineChildren` (0x007EF610) hands `Advance` (0x007F1910) the children in the file's order (0x007EF652): of two that
/// hold, the one listed first is taken, whatever their indices.
#[test]
fn line_children_0x007ef610_the_first_listed_child_that_holds_is_taken() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let lines = vec![Some(npc(&[3])), Some(npc(&[])), Some(npc(&[])), Some(reply(&[2, 1]))];
    let next = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(3))
    };
    assert_eq!(next, Some(2));
}

/// `LineChildren` (0x007EF610): a child is an index into the conversation's lines, so two lines may name the same child,
/// and each leads to it.
#[test]
fn line_children_0x007ef610_children_are_indices_shared_between_lines() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let lines = vec![Some(npc(&[1, 2])), Some(reply(&[3])), Some(reply(&[3])), Some(npc(&[]))];
    for r in [1, 2] {
        let next = {
            let mut said = Spoken {
                used: HashSet::new(),
                passed: 0,
            };
            advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(r))
        };
        assert_eq!(next, Some(3), "reply {r}");
    }
}

/// Scripts whose every plot flag gives one answer, and which record each GetPlotFlag asked: plot, flag, owner.
struct Asked {
    answer: bool,
    asked: Vec<(String, i32, u32)>,
}
impl Scripts for Asked {
    fn run(&mut self, _: &mut World, _: &str, _: u32) -> Result<Option<i32>, String> {
        Err("no scripts".into())
    }
    fn plot_flag(&mut self, _: &mut World, plot: &str, flag: i32, owner: u32) -> bool {
        self.asked.push((plot.to_string(), flag, owner));
        self.answer
    }
    fn set_plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: bool, _: u32) {}
    fn release_look_at(&mut self, _: &mut World, _: u32) -> Option<ReleaseShown> {
        None
    }
    fn deliver_now(&mut self, _: &mut World, _: u32, _: crate::scripting::events::EventData) {}
}

fn plot_line(plot: &str, flag: i32, test: u8) -> L {
    L {
        condition: C {
            plot: plot.into(),
            flag,
            test,
            ..C::default()
        },
        ..L::default()
    }
}

/// `PlotConditionHolds` (0x007EF090): a condition with no plot (length +0x14 zero, 0x007EF095) holds at once, and
/// GetPlotFlag is not asked, whatever the test.
#[test]
fn plot_condition_holds_0x007ef090_no_plot_holds_unasked() {
    let mut world = World::default();
    for test in [0, 1] {
        let mut scripts = Asked {
            answer: false,
            asked: Vec::new(),
        };
        assert!(plot_holds(&mut world, &mut scripts, 7, &plot_line("", 3, test)));
        assert!(scripts.asked.is_empty());
    }
}

/// `PlotConditionHolds` (0x007EF090): a set flag holds where the test expects it set (0x007EF0D7..0x007EF0E0).
#[test]
fn plot_condition_holds_0x007ef090_set_flag_meets_set_test() {
    let mut world = World::default();
    let mut scripts = Asked {
        answer: true,
        asked: Vec::new(),
    };
    assert!(plot_holds(&mut world, &mut scripts, 7, &plot_line("p", 3, 1)));
}

/// `PlotConditionHolds` (0x007EF090): a clear flag holds where the test expects it clear, and the answer and the test
/// differing fails either way.
#[test]
fn plot_condition_holds_0x007ef090_clear_flag_meets_clear_test_and_a_mismatch_fails() {
    let mut world = World::default();
    let mut clear = Asked {
        answer: false,
        asked: Vec::new(),
    };
    assert!(plot_holds(&mut world, &mut clear, 7, &plot_line("p", 3, 0)));
    assert!(!plot_holds(&mut world, &mut clear, 7, &plot_line("p", 3, 1)));
    let mut set = Asked {
        answer: true,
        asked: Vec::new(),
    };
    assert!(!plot_holds(&mut world, &mut set, 7, &plot_line("p", 3, 0)));
}

/// `PlotConditionHolds` (0x007EF090): GetPlotFlag is asked once, for the line's own plot and flag, with the
/// conversation's owner (this+0x28, 0x007EF0C6).
#[test]
fn plot_condition_holds_0x007ef090_asks_the_lines_plot_and_flag_for_the_owner() {
    let mut world = World::default();
    let mut scripts = Asked {
        answer: true,
        asked: Vec::new(),
    };
    plot_holds(&mut world, &mut scripts, 42, &plot_line("plot_guid", 130, 1));
    assert_eq!(scripts.asked, vec![("plot_guid".to_string(), 130, 42)]);
}

/// `PlotConditionHolds` (0x007EF090) tests no flag value: 0 and -1 are asked as any other, and the answer decides.
#[test]
fn plot_condition_holds_0x007ef090_any_flag_is_asked() {
    let mut world = World::default();
    for flag in [0, -1] {
        let mut scripts = Asked {
            answer: true,
            asked: Vec::new(),
        };
        assert!(plot_holds(&mut world, &mut scripts, 7, &plot_line("p", flag, 1)));
        assert_eq!(scripts.asked, vec![("p".to_string(), flag, 7)]);
    }
}

/// `IsLineAvailable` (0x007F0D30) hands `PlotConditionHolds` the line's test byte as 0 or 1 (`TEST AL,AL; SETNZ AL` at
/// 0x007F0DAA): a test of 255 expects the flag set, as 1 does.
#[test]
fn plot_condition_holds_0x007ef090_a_test_of_255_expects_set() {
    let mut world = World::default();
    let mut set = Asked {
        answer: true,
        asked: Vec::new(),
    };
    assert!(plot_holds(&mut world, &mut set, 7, &plot_line("p", 3, 255)));
    let mut clear = Asked {
        answer: false,
        asked: Vec::new(),
    };
    assert!(!plot_holds(&mut world, &mut clear, 7, &plot_line("p", 3, 255)));
}

/// `GameModeDialog::AcceptData` (0x0068FDA0) refuses a conversation `Conversation::Start` (0x007F2210) refuses: no start
/// line holds (`FirstAvailableStart` answers -1), whether the list is empty or every start's condition fails.
#[test]
fn accept_data_0x0068fda0_refuses_a_conversation_with_no_start_line() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let empty = |t: u32| t == 0;
    let shut = L {
        text: 5,
        condition: scripted("no"),
        ..npc(&[])
    };
    let lines = vec![Some(shut)];
    for starts in [&[][..], &[0][..]] {
        let probe = {
            let mut said = Spoken {
                used: HashSet::new(),
                passed: 0,
            };
            probe_start(&mut world, &mut scripts, owner, &lines, starts, &mut said, empty)
        };
        assert_eq!(probe, StartProbe::Refused);
    }
}

/// `Conversation::Start` (0x007F2210) answers `!IsLineAmbient` of the opening it found (0x007F2342): an ambient opening is
/// found, so `AcceptData` (0x0068FDA0) refuses the mode and `PlayStartLine` (0x007F2370) plays that very line as a bark.
#[test]
fn accept_data_0x0068fda0_hands_an_ambient_opening_on_as_found() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let empty = |t: u32| t == 0;
    let shut = L {
        text: 5,
        condition: scripted("no"),
        ..npc(&[])
    };
    let ambient = L {
        text: 6,
        ambient: true,
        ..npc(&[])
    };
    let lines = vec![Some(shut), Some(ambient)];
    let probe = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        probe_start(&mut world, &mut scripts, owner, &lines, &[0, 1], &mut said, empty)
    };
    assert_eq!(probe, StartProbe::Opening(1));
    assert!(
        lines[1].as_ref().unwrap().ambient,
        "the opening found is the ambient one"
    );
}

/// `IsLineAmbient` (0x007EF660) answers true for a line whose ConversationLineAmbient byte (0x2FAF) is set: `PlayLine`'s
/// probe (0x007F1F5B `test al, al; jnz keep`) keeps such a line as the opening even with no text, and leaves the pass
/// count (+0x90) as it was (the reset at 0x007F1F84 is the non-ambient keep's).
#[test]
fn is_line_ambient_0x007ef660_keeps_a_blank_ambient_line_as_the_opening() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let blank = L {
        ambient: true,
        ..npc(&[])
    };
    let mut passed = 3;
    let probe = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: std::mem::take(&mut passed),
        };
        let probe = probe_start(&mut world, &mut scripts, owner, &[Some(blank)], &[0], &mut said, |t| {
            t == 0
        });
        passed = said.passed;
        probe
    };
    assert_eq!(probe, StartProbe::Opening(0));
    assert_eq!(passed, 3, "an ambient opening does not reset the pass count");
}

/// A line without ConversationLineAmbient is not ambient (`IsLineAmbient` 0x007EF660 zeroes its byte at 0x007EF66E before
/// the read): the same blank line is passed over, and with nothing under it the start is refused.
#[test]
fn is_line_ambient_0x007ef660_a_line_without_the_flag_is_not_ambient() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let blank = npc(&[]);
    assert!(!blank.ambient);
    let mut passed = 0;
    let probe = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: std::mem::take(&mut passed),
        };
        let probe = probe_start(&mut world, &mut scripts, owner, &[Some(blank)], &[0], &mut said, |t| {
            t == 0
        });
        passed = said.passed;
        probe
    };
    assert_eq!(probe, StartProbe::Refused);
    assert_eq!(passed, 1, "the blank line was passed over");
}

/// `IsLineAmbient` (0x007EF660) reads the line at the index it is given (`GetLine` 0x0068D840 at 0x007EF673): in one
/// conversation a blank line without the flag is passed over and the blank ambient line under it is the opening.
#[test]
fn is_line_ambient_0x007ef660_answers_for_each_line_on_its_own() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let lines = vec![
        Some(npc(&[1])),
        Some(L {
            ambient: true,
            ..npc(&[])
        }),
    ];
    let mut passed = 0;
    let probe = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: std::mem::take(&mut passed),
        };
        let probe = probe_start(&mut world, &mut scripts, owner, &lines, &[0], &mut said, |t| t == 0);
        passed = said.passed;
        probe
    };
    assert_eq!(probe, StartProbe::Opening(1));
    assert_eq!(passed, 1, "only the first line was passed over");
}

/// The line's ambient flag that a condition leaves for its script (0x007F04CA) is each line's own: a line without it
/// clears what an ambient line left.
#[test]
fn is_line_ambient_0x007ef660_a_conditions_ambient_global_is_its_own_lines() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let ambient = L {
        ambient: true,
        ..L::default()
    };
    assert!(script_holds(&mut world, &mut scripts, 0, &ambient));
    assert!(world.conversation_globals.ambient);
    assert!(script_holds(&mut world, &mut scripts, 0, &L::default()));
    assert!(!world.conversation_globals.ambient);
}

/// `LineCondPlotGuid` (0x007EF6B0) answers the condition's plot GUID (0x300C in the condition struct 0x2FB0), which
/// `IsLineAvailable` (0x007F0D30) asks of GetPlotFlag with the condition's flag: the answer must meet the test.
#[test]
fn line_cond_plot_guid_0x007ef6b0_names_the_plot_whose_flag_is_asked() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let line = |test| L {
        condition: C {
            plot: "p".into(),
            flag: 3,
            test,
            ..C::default()
        },
        ..L::default()
    };
    assert!(!plot_holds(&mut world, &mut scripts, 0, &line(1)));
    assert!(plot_holds(&mut world, &mut scripts, 0, &line(0)));
    // Another plot's flag 3 is not the one asked.
    scripts.flags.push(("q".into(), 3, true));
    assert!(!plot_holds(&mut world, &mut scripts, 0, &line(1)));
    scripts.flags.push(("p".into(), 3, true));
    assert!(plot_holds(&mut world, &mut scripts, 0, &line(1)));
    assert!(!plot_holds(&mut world, &mut scripts, 0, &line(0)));
}

/// `LineCondPlotGuid` (0x007EF6B0) answers "" for a line without a condition struct (0x007EF6F0 to 0x007EF729): its plot
/// condition holds, and the line is offered.
#[test]
fn line_cond_plot_guid_0x007ef6b0_a_line_without_a_condition_holds() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let l = L::default();
    assert_eq!(l.condition.plot, "");
    assert!(plot_holds(&mut world, &mut scripts, 0, &l));
    assert!(is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::new(), 0),
        0,
        &l
    ));
}

/// `LineCondPlotGuid` (0x007EF6B0) answers "" for a condition struct without the GUID (the default stored at 0x007EF700):
/// no plot, so the condition holds whatever its flag and test, without the flag's value deciding.
#[test]
fn line_cond_plot_guid_0x007ef6b0_a_condition_without_a_plot_holds_whatever_its_flag_and_test() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    for test in [0, 1] {
        let l = L {
            condition: C {
                flag: 3,
                test,
                ..C::default()
            },
            ..L::default()
        };
        assert!(plot_holds(&mut world, &mut scripts, 0, &l), "test {test}");
    }
}

/// `LineCondPlotFlag` (0x007EF740) answers the flag as stored (ReadDword at 0x007EF7AE), and `IsLineAvailable`
/// (0x007F0D30) asks that very flag of the plot: another flag of the same plot set does not make it hold.
#[test]
fn line_cond_plot_flag_0x007ef740_asks_the_stored_flag_of_the_plot() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let l = L {
        condition: C {
            plot: "p".into(),
            flag: 7,
            test: 1,
            ..C::default()
        },
        ..L::default()
    };
    scripts.flags.push(("p".into(), 6, true));
    assert!(!plot_holds(&mut world, &mut scripts, 0, &l));
    assert!(!is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::new(), 0),
        0,
        &l
    ));
    scripts.flags.push(("p".into(), 7, true));
    assert!(plot_holds(&mut world, &mut scripts, 0, &l));
    assert!(is_line_available(
        &mut world,
        &mut scripts,
        0,
        &said(&HashSet::new(), 0),
        0,
        &l
    ));
}

/// A condition without its flag field reads 0 (`LineCondPlotFlag` 0x007EF740, the default at 0x007EF790), and flag 0 is
/// asked like any other: GetPlotFlag's answer for flag 0, against the test, decides.
#[test]
fn line_cond_plot_flag_0x007ef740_a_missing_flag_asks_flag_0() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let line = |test| L {
        condition: C {
            plot: "p".into(),
            test,
            ..C::default()
        },
        ..L::default()
    };
    assert_eq!(line(1).condition.flag, 0);
    assert!(!plot_holds(&mut world, &mut scripts, 0, &line(1)));
    assert!(plot_holds(&mut world, &mut scripts, 0, &line(0)));
    scripts.flags.push(("p".into(), 0, true));
    assert!(plot_holds(&mut world, &mut scripts, 0, &line(1)));
    assert!(!plot_holds(&mut world, &mut scripts, 0, &line(0)));
}

/// A line without a condition struct reads flag 0 (`LineCondPlotFlag` 0x007EF740, 0x007EF7B9) and plot "" (0x007EF6B0):
/// its plot condition holds even where flag 0 of some plot is set or unset.
#[test]
fn line_cond_plot_flag_0x007ef740_a_line_without_a_condition_holds_whatever_flag_0_is() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let l = L::default();
    assert_eq!((l.condition.plot.as_str(), l.condition.flag), ("", 0));
    assert!(plot_holds(&mut world, &mut scripts, 0, &l));
    scripts.flags.push(("".into(), 0, true));
    assert!(plot_holds(&mut world, &mut scripts, 0, &l));
}

/// `LineCondPlotTest` (0x007EF7D0) answers the condition's test byte; `PlotConditionHolds` (0x007EF090) holds when
/// GetPlotFlag's answer equals it: test 1 on a set flag, test 0 on a clear one.
#[test]
fn line_cond_plot_test_0x007ef7d0_the_flag_must_meet_the_test() {
    let mut world = World::default();
    for (answer, test, holds) in [(true, 1, true), (false, 1, false), (true, 0, false), (false, 0, true)] {
        let mut scripts = Asked {
            answer,
            asked: Vec::new(),
        };
        assert_eq!(
            plot_holds(&mut world, &mut scripts, 7, &plot_line("p", 3, test)),
            holds,
            "flag {answer}, test {test}"
        );
        assert_eq!(scripts.asked, [("p".to_string(), 3, 7)]);
    }
}

/// `IsLineAvailable` (0x007F0D30) makes the test a bool (`TEST AL,AL; SETNZ AL` at 0x007F0DAA): any non-zero byte is
/// true, so 0xFF and 2 hold on a set flag and fail on a clear one, as 1 does.
#[test]
fn line_cond_plot_test_0x007ef7d0_any_non_zero_test_is_true() {
    let mut world = World::default();
    for test in [1, 2, 0xFF] {
        for answer in [true, false] {
            let mut scripts = Asked {
                answer,
                asked: Vec::new(),
            };
            assert_eq!(
                plot_holds(&mut world, &mut scripts, 7, &plot_line("p", 3, test)),
                answer,
                "test {test}, flag {answer}"
            );
        }
    }
}

/// A condition struct without its test reads 1 (`LineCondPlotTest` 0x007EF7D0, the default at 0x007EF820; DAOLib's
/// parser stores 0xFF there, as non-zero): the condition holds only when the plot's flag is set, through
/// `IsLineAvailable` too.
#[test]
fn line_cond_plot_test_0x007ef7d0_a_missing_test_holds_only_on_a_set_flag() {
    let mut world = World::default();
    for missing in [1, 0xFF] {
        for answer in [true, false] {
            let mut scripts = Asked {
                answer,
                asked: Vec::new(),
            };
            let l = plot_line("p", 3, missing);
            assert_eq!(plot_holds(&mut world, &mut scripts, 7, &l), answer);
            assert_eq!(
                is_line_available(&mut world, &mut scripts, 7, &said(&HashSet::new(), 0), 0, &l),
                answer
            );
        }
    }
}

/// A line without a condition struct reads test 1 (`LineCondPlotTest` 0x007EF7D0, 0x007EF846) and plot "": the plot
/// condition holds and GetPlotFlag is not asked, even with a clear flag.
#[test]
fn line_cond_plot_test_0x007ef7d0_a_line_without_a_condition_holds_unasked() {
    let mut world = World::default();
    let mut scripts = Asked {
        answer: false,
        asked: Vec::new(),
    };
    assert!(plot_holds(&mut world, &mut scripts, 7, &L::default()));
    assert!(scripts.asked.is_empty());
}

/// `GetLineConditionScript` (0x007EF850) answers the condition's script (0x300F in the condition struct 0x2FB0), which
/// `RunLineConditionScript` (0x007F0420) runs: the condition holds only on a non-zero int, and fails on 0 or a script
/// that cannot be run.
#[test]
fn get_line_condition_script_0x007ef850_names_the_script_that_decides() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let line = |script: &str| L {
        condition: scripted(script),
        ..L::default()
    };
    assert!(script_holds(&mut world, &mut scripts, 0, &line("yes")));
    assert!(!script_holds(&mut world, &mut scripts, 0, &line("no")));
    assert!(!script_holds(&mut world, &mut scripts, 0, &line("missing")));
    assert_eq!(scripts.ran, ["yes", "no", "missing"]);
}

/// A line without a condition struct answers "" (`GetLineConditionScript` 0x007EF850, 0x007EF8C9): no script is run and
/// the condition holds.
#[test]
fn get_line_condition_script_0x007ef850_a_line_without_a_condition_runs_nothing() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let l = L::default();
    assert_eq!(l.condition.script, "");
    assert!(script_holds(&mut world, &mut scripts, 0, &l));
    assert!(scripts.ran.is_empty());
}

/// A condition struct without its script answers "" (`GetLineConditionScript` 0x007EF850, the default at 0x007EF8A0):
/// no script is run and the script condition holds, though the struct names a plot and a parameter.
#[test]
fn get_line_condition_script_0x007ef850_a_condition_without_a_script_holds() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let l = L {
        condition: C {
            plot: "p".into(),
            flag: 3,
            test: 1,
            parameter: 5,
            ..C::default()
        },
        ..L::default()
    };
    assert!(script_holds(&mut world, &mut scripts, 0, &l));
    assert!(scripts.ran.is_empty());
    assert_eq!(world.conversation_globals.parameter, 5);
}

/// The plot flags set when the reply `reply` is taken from an NPC line through `Advance` (0x007F1910), which acts the
/// reply (`RunLineAction` 0x007F0560, whose plot is `GetLineActionPlotGuid` 0x007EF970).
fn flags_set_taking(reply: L) -> Vec<(String, i32, bool)> {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let npc = L {
        children: vec![1],
        ..L::default()
    };
    let reply = L { player: true, ..reply };
    let lines = [Some(npc), Some(reply)];
    {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut scripts, 0, &lines, &mut said, 0, Answer::Reply(1))
    };
    scripts.set
}

/// `GetLineActionPlotGuid` (0x007EF970) answers the action struct's 0x300C string as written: the line's action sets
/// that plot's flag to its test.
#[test]
fn get_line_action_plot_guid_0x007ef970_names_the_plot_whose_flag_is_set() {
    let set = flags_set_taking(L {
        action: C {
            plot: "plt_den200".into(),
            flag: 3,
            test: 1,
            ..C::default()
        },
        ..L::default()
    });
    assert_eq!(set, [("plt_den200".to_string(), 3, true)]);
}

/// A line without an action struct answers "" (`JZ` at 0x007EF9B0 to 0x007EF9E9, the string at 0x00ADEF14): its action
/// sets no plot flag.
#[test]
fn get_line_action_plot_guid_0x007ef970_a_line_without_an_action_sets_no_flag() {
    let l = L::default();
    assert_eq!(l.action.plot, "");
    assert!(flags_set_taking(l).is_empty());
}

/// An action struct without the GUID answers "" (the default stored at 0x007EF9C0): no flag is set, whatever flag and
/// test the struct holds, and its script still runs.
#[test]
fn get_line_action_plot_guid_0x007ef970_an_action_without_a_plot_sets_no_flag() {
    for test in [0, 1] {
        let set = flags_set_taking(L {
            action: C {
                script: "yes".into(),
                flag: 3,
                test,
                ..C::default()
            },
            ..L::default()
        });
        assert!(set.is_empty(), "test {test}");
    }
}

/// The plot is the action struct's (`PUSH 0x2FB1` at 0x007EF985), not the condition's (0x2FB0): a plot named only in the
/// condition is not set, and the action's own is set whatever the condition names.
#[test]
fn get_line_action_plot_guid_0x007ef970_reads_the_action_not_the_condition() {
    let condition = C {
        plot: "plt_cond".into(),
        flag: 5,
        test: 0,
        ..C::default()
    };
    assert!(
        flags_set_taking(L {
            condition: condition.clone(),
            ..L::default()
        })
        .is_empty()
    );
    let set = flags_set_taking(L {
        condition,
        action: C {
            plot: "plt_act".into(),
            flag: 2,
            test: 1,
            ..C::default()
        },
        ..L::default()
    });
    assert_eq!(set, [("plt_act".to_string(), 2, true)]);
}

/// A line whose action names plot `p`, flag `flag` and test 1.
fn acting_on_flag(flag: i32) -> L {
    L {
        action: C {
            plot: "p".into(),
            flag,
            test: 1,
            ..C::default()
        },
        ..L::default()
    }
}

/// `GetLineActionPlotFlag` (0x007EFA00) answers the action struct's 0x300D dword whole (ReadDwordAt 0x004EBCF8): the
/// line's action sets that very flag of its plot, a flag past 16 bits included.
#[test]
fn get_line_action_plot_flag_0x007efa00_the_action_sets_the_whole_stored_flag() {
    for flag in [3, 0x0001_0005] {
        assert_eq!(
            flags_set_taking(acting_on_flag(flag)),
            [("p".to_string(), flag, true)],
            "flag {flag}"
        );
    }
}

/// A line without an action struct answers flag 0 (`JZ` at 0x007EFA40 to `XOR EAX,EAX` at 0x007EFA79).
#[test]
fn get_line_action_plot_flag_0x007efa00_a_line_without_an_action_gives_flag_zero() {
    let l = L::default();
    assert_eq!(l.action.flag, 0);
    assert!(flags_set_taking(l).is_empty());
}

/// An action struct without the flag field answers ReadDword's default, 0 (stored at 0x007EFA50), passed on as any
/// other flag: the action sets flag 0 of its plot to its test.
#[test]
fn get_line_action_plot_flag_0x007efa00_a_missing_flag_sets_flag_zero() {
    let l = L {
        action: C {
            plot: "p".into(),
            test: 1,
            ..C::default()
        },
        ..L::default()
    };
    assert_eq!(flags_set_taking(l), [("p".to_string(), 0, true)]);
}

/// The flag is the action struct's (`PUSH 0x2FB1` at 0x007EFA15), not the condition's (0x2FB0): the condition's flag
/// of the same plot is not the one set.
#[test]
fn get_line_action_plot_flag_0x007efa00_reads_the_action_not_the_condition() {
    let l = L {
        condition: C {
            plot: "p".into(),
            flag: 9,
            test: 0,
            ..C::default()
        },
        ..acting_on_flag(4)
    };
    assert_eq!(flags_set_taking(l), [("p".to_string(), 4, true)]);
}

/// A line whose action sets flag 3 of plot `p` with test `test`.
fn acting_with_test(test: u8) -> L {
    L {
        action: C {
            plot: "p".into(),
            flag: 3,
            test,
            ..C::default()
        },
        ..L::default()
    }
}

/// `GetLineActionPlotTest` (0x007EFA90) answers the action struct's 0x300E byte (ReadByte at 0x007EFAFB): the line's
/// action writes it as the flag's value, 0 clearing the flag and 1 setting it.
#[test]
fn get_line_action_plot_test_0x007efa90_the_test_is_the_value_written() {
    assert_eq!(flags_set_taking(acting_with_test(0)), [("p".to_string(), 3, false)]);
    assert_eq!(flags_set_taking(acting_with_test(1)), [("p".to_string(), 3, true)]);
}

/// The byte comes back whole and `RunAction` makes it a bool (`setnz` at 0x007EEE96): 2 and 0xFF set the flag as 1 does.
#[test]
fn get_line_action_plot_test_0x007efa90_any_non_zero_test_sets_the_flag() {
    for test in [2, 0xFF] {
        assert_eq!(
            flags_set_taking(acting_with_test(test)),
            [("p".to_string(), 3, true)],
            "test {test}"
        );
    }
}

/// An action struct without the test answers 1 (the default stored at 0x007EFAE0; DAOLib's parser stores 0xFF there,
/// as non-zero): an action naming a plot and a flag but no test sets the flag.
#[test]
fn get_line_action_plot_test_0x007efa90_a_missing_test_sets_the_flag() {
    for missing in [1, 0xFF] {
        assert_eq!(
            flags_set_taking(acting_with_test(missing)),
            [("p".to_string(), 3, true)],
            "default {missing}"
        );
    }
}

/// A line without an action struct answers 1 (`MOV AL,1` at 0x007EFB06) with no plot (0x007EF970): no flag is written,
/// set or cleared.
#[test]
fn get_line_action_plot_test_0x007efa90_a_line_without_an_action_writes_no_flag() {
    let l = L::default();
    assert_eq!(l.action.plot, "");
    assert!(flags_set_taking(l).is_empty());
}

/// The test is the action struct's (`PUSH 0x2FB1` at 0x007EFAA5), not the condition's (0x2FB0): a condition testing
/// for a clear flag does not make the action clear it, nor one testing for a set flag make it set it.
#[test]
fn get_line_action_plot_test_0x007efa90_reads_the_action_not_the_condition() {
    for (condition, action, value) in [(0, 1, true), (1, 0, false)] {
        let l = L {
            condition: C {
                plot: "p".into(),
                flag: 3,
                test: condition,
                ..C::default()
            },
            ..acting_with_test(action)
        };
        assert_eq!(flags_set_taking(l), [("p".to_string(), 3, value)]);
    }
}

/// What taking the reply `reply` from an NPC line through `Advance` (0x007F1910) runs and sets, in order, the
/// conversation's owner 7: the reply's action (`RunLineAction` 0x007F0560, its script `GetLineActionScript` 0x007EFB10).
fn steps_taking(reply: L) -> Vec<Step> {
    let mut world = World::default();
    let mut log = Log::default();
    let npc = L {
        children: vec![1],
        ..L::default()
    };
    let reply = L { player: true, ..reply };
    let lines = [Some(npc), Some(reply)];
    {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut log, 7, &lines, &mut said, 0, Answer::Reply(1))
    };
    log.0
}

/// The script names run by `steps`, each with its OBJECT_SELF.
fn ran(steps: &[Step]) -> Vec<(String, u32)> {
    steps
        .iter()
        .filter_map(|s| match s {
            Step::Ran(name, owner, _) => Some((name.clone(), *owner)),
            Step::Set(..) => None,
        })
        .collect()
}

/// `GetLineActionScript` (0x007EFB10) answers the action struct's 0x300F string as written: taking the line runs that
/// script with the conversation's owner as OBJECT_SELF.
#[test]
fn get_line_action_script_0x007efb10_names_the_script_the_action_runs() {
    let steps = steps_taking(L {
        action: scripted("den200_act"),
        ..L::default()
    });
    assert_eq!(ran(&steps), [("den200_act".to_string(), 7)]);
}

/// A line without an action struct answers "" (`JZ` at 0x007EFB50 to 0x007EFB89, the string at 0x00ADEF14): taking it
/// runs no script.
#[test]
fn get_line_action_script_0x007efb10_a_line_without_an_action_runs_nothing() {
    let l = L::default();
    assert_eq!(l.action.script, "");
    assert!(steps_taking(l).is_empty());
}

/// An action struct without the script answers "" (the default stored at 0x007EFB60): no script runs, and the plot it
/// names is still set.
#[test]
fn get_line_action_script_0x007efb10_an_action_without_a_script_still_sets_its_plot() {
    let steps = steps_taking(L {
        action: C {
            plot: "p".into(),
            flag: 3,
            test: 1,
            ..C::default()
        },
        ..L::default()
    });
    assert_eq!(steps, [Step::Set("p".into(), 3, true, 7)]);
}

/// The script is the action struct's (`PUSH 0x2FB1` at 0x007EFB25), not the condition's (0x2FB0): taking a line runs
/// its action's script alone, and a line whose condition alone names one runs none.
#[test]
fn get_line_action_script_0x007efb10_reads_the_action_not_the_condition() {
    let steps = steps_taking(L {
        condition: scripted("cond"),
        action: scripted("act"),
        ..L::default()
    });
    assert_eq!(ran(&steps), [("act".to_string(), 7)]);
    assert!(
        steps_taking(L {
            condition: scripted("cond"),
            ..L::default()
        })
        .is_empty()
    );
}

/// `RunLineAction` (0x007F0560) acts the line it is given (`PUSH EDI` before each reader, 0x007F056C..0x007F0590): taking
/// reply 1 runs its action's script for the conversation's owner, not the NPC line's nor its sibling reply's.
#[test]
fn run_line_action_0x007f0560_runs_the_given_lines_own_action() {
    let mut world = World::default();
    let mut log = Log::default();
    let lines = [
        Some(L {
            children: vec![1, 2],
            action: scripted("npc_act"),
            ..L::default()
        }),
        Some(L {
            player: true,
            action: scripted("taken"),
            ..L::default()
        }),
        Some(L {
            player: true,
            action: scripted("other"),
            ..L::default()
        }),
    ];
    {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(&mut world, &mut log, 7, &lines, &mut said, 0, Answer::Reply(1))
    };
    assert_eq!(ran(&log.0), [("taken".to_string(), 7)]);
}

/// `RunLineAction` (0x007F0560) hands `RunAction` the action's script parameter (0x007EFBA0), not the condition's: the
/// action's script sees it as the conversation parameter while it runs.
#[test]
fn run_line_action_0x007f0560_the_script_sees_the_actions_parameter() {
    let steps = steps_taking(L {
        condition: C {
            parameter: 9,
            ..C::default()
        },
        action: C {
            script: "s".into(),
            parameter: 42,
            ..C::default()
        },
        ..L::default()
    });
    assert_eq!(
        steps,
        [Step::Ran(
            "s".into(),
            7,
            ConversationGlobals {
                parameter: 42,
                ambient: false
            }
        )]
    );
}

/// `RunLineAction` (0x007F0560) hands `RunAction` the action's plot, flag and test (0x007EF970, 0x007EFA00, 0x007EFA90):
/// after the script runs, the flag is written to the test, a test of 0 clearing it.
#[test]
fn run_line_action_0x007f0560_sets_the_actions_flag_to_its_test_after_the_script() {
    for (test, value) in [(0, false), (1, true)] {
        let steps = steps_taking(L {
            action: C {
                plot: "p".into(),
                flag: 4,
                test,
                script: "s".into(),
                ..C::default()
            },
            ..L::default()
        });
        assert_eq!(steps.len(), 2, "test {test}");
        assert!(matches!(&steps[0], Step::Ran(n, 7, _) if n == "s"), "the script first");
        assert_eq!(steps[1], Step::Set("p".into(), 4, value, 7), "test {test}");
    }
}

/// `RunLineAction` (0x007F0560) answers `RunAction`'s AL as it is (the call at 0x007F059B, then `RET 4`): `Advance` goes on
/// to the reply's NPC child after an action with no script or a script that ran, and stops after one whose script cannot
/// be run, which still has its plot flag set.
#[test]
fn run_line_action_0x007f0560_answers_whether_the_action_could_be_run() {
    let take = |action: C| {
        let mut world = World::default();
        let mut log = Log::default();
        let lines = [
            Some(L {
                children: vec![1],
                ..L::default()
            }),
            Some(L {
                player: true,
                children: vec![2],
                action,
                ..L::default()
            }),
            Some(L::default()),
        ];
        let next = {
            let mut said = Spoken {
                used: HashSet::new(),
                passed: 0,
            };
            advance(&mut world, &mut log, 7, &lines, &mut said, 0, Answer::Reply(1))
        };
        (next, log.0)
    };
    let plotted = |script: &str| C {
        plot: "p".into(),
        flag: 3,
        test: 1,
        script: script.into(),
        ..C::default()
    };
    assert_eq!(take(plotted("")).0, Some(2), "no script");
    assert_eq!(take(plotted("s")).0, Some(2), "a script that ran");
    assert_eq!(take(plotted("zero")).0, Some(2), "a script answering 0 still ran");
    let (next, steps) = take(plotted("missing"));
    assert_eq!(next, None, "a script that cannot be run");
    assert_eq!(steps.last(), Some(&Step::Set("p".into(), 3, true, 7)));
}

/// `PlayLine` (0x007F1EF0) acts a line passed over through `RunLineAction` (0x007F0560) and stops on its false (0x007F2177
/// `test al, al; jz fail`): the start probe is refused where the passed-over opening's action cannot be run, and goes on
/// through its empty reply to the next NPC line where it can.
#[test]
fn run_line_action_0x007f0560_a_failed_passed_over_action_refuses_the_start() {
    let probe = |script: &str| {
        let mut world = World::default();
        let mut log = Log::default();
        let lines = [
            Some(L {
                children: vec![1],
                action: scripted(script),
                ..L::default()
            }),
            Some(L {
                player: true,
                children: vec![2],
                ..L::default()
            }),
            Some(L {
                text: 5,
                ..L::default()
            }),
        ];
        let found = {
            let mut said = Spoken {
                used: HashSet::new(),
                passed: 0,
            };
            probe_start(&mut world, &mut log, 7, &lines, &[0], &mut said, |t| t == 0)
        };
        (found, ran(&log.0))
    };
    assert_eq!(probe("s"), (StartProbe::Opening(2), vec![("s".to_string(), 7)]));
    assert_eq!(
        probe("missing"),
        (StartProbe::Refused, vec![("missing".to_string(), 7)])
    );
}

/// `PlayLine` (0x007F1EF0) with no start line (+0x3C -1, 0x007F1F2B): an ambient line, or one with text, becomes the start
/// line (0x007F1F92) with nothing of it done (no switches, no marks, no action). A line not ambient sets the count of lines
/// passed over to 0 (0x007F1F84); an ambient one jumps past it (0x007F1F5B) and leaves the count as it was.
#[test]
fn play_line_0x007f1ef0_probe_takes_the_opening_without_playing_it() {
    let (mut world, _, owner, a, _) = switch_world();
    for (ambient, text, after) in [(true, 0, 5), (false, 5, 0)] {
        let mut log = Log::default();
        let lines = [Some(L {
            ambient,
            text,
            visibility: 1,
            action: scripted("s"),
            switches: vec![("a".into(), 1)],
            ..L::default()
        })];
        let (mut once, mut passed) = (HashSet::new(), 5);
        let found = {
            let mut said = Spoken {
                used: std::mem::take(&mut once),
                passed: std::mem::take(&mut passed),
            };
            let probe = probe_start(&mut world, &mut log, owner, &lines, &[0], &mut said, |t| t == 0);
            once = said.used;
            passed = said.passed;
            probe
        };
        assert_eq!(found, StartProbe::Opening(0), "ambient {ambient}");
        assert_eq!(passed, after, "ambient {ambient}");
        assert!(once.is_empty() && log.0.is_empty(), "ambient {ambient}");
        assert!(!world.get(a).unwrap().active, "no switch: ambient {ambient}");
    }
}

/// `PlayLine` (0x007F1EF0) with no start line: a line passed over adds one to the count (0x007F1FA3), and then its tail
/// runs: marked (Visibility 1, 0x007F2165) and its action run (0x007F2170), whose failure answers false (0x007F2177).
#[test]
fn play_line_0x007f1ef0_probe_counts_marks_and_acts_a_line_passed_over() {
    let mut world = World::default();
    let mut log = Log::default();
    let lines = [Some(L {
        visibility: 1,
        action: scripted("missing"),
        ..L::default()
    })];
    let (mut once, mut passed) = (HashSet::new(), 0);
    let found = {
        let mut said = Spoken {
            used: std::mem::take(&mut once),
            passed: std::mem::take(&mut passed),
        };
        let probe = probe_start(&mut world, &mut log, 7, &lines, &[0], &mut said, |t| t == 0);
        once = said.used;
        passed = said.passed;
        probe
    };
    assert_eq!(found, StartProbe::Refused);
    assert_eq!(passed, 1);
    assert!(once.contains(&0), "marked before its action");
    assert_eq!(ran(&log.0), [("missing".to_string(), 7)]);
}

/// Scripts that note the conversation parameter each script sees when it runs, and answer 1.
#[derive(Default)]
struct SeesParameter {
    seen: Vec<(String, i32)>,
}
impl Scripts for SeesParameter {
    fn run(&mut self, world: &mut World, name: &str, _: u32) -> Result<Option<i32>, String> {
        self.seen.push((name.to_string(), world.conversation_globals.parameter));
        Ok(Some(1))
    }
    fn plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: u32) -> bool {
        false
    }
    fn set_plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: bool, _: u32) {}
    fn release_look_at(&mut self, _: &mut World, _: u32) -> Option<ReleaseShown> {
        None
    }
    fn deliver_now(&mut self, _: &mut World, _: u32, _: crate::scripting::events::EventData) {}
}

/// A line whose condition runs `script` with `parameter`.
fn with_parameter(script: &str, parameter: i32) -> L {
    L {
        condition: C {
            script: script.into(),
            parameter,
            ..C::default()
        },
        ..L::default()
    }
}

/// `GetLineConditionScriptParameter` (0x007EF8E0) answers the dword at 0x3010 of the condition struct 0x2FB0, all 32
/// bits (ReadDwordAt 0x004EBCF8): `RunLineConditionScript` (0x007F0420) leaves it for the condition's script, which
/// sees it as it runs, a value past 16 bits and a negative one as they are.
#[test]
fn get_line_condition_script_parameter_0x007ef8e0_the_script_sees_the_whole_dword() {
    let mut world = World::default();
    let mut scripts = SeesParameter::default();
    for parameter in [3, 0x0001_0005, -2] {
        assert!(script_holds(
            &mut world,
            &mut scripts,
            0,
            &with_parameter("s", parameter)
        ));
        assert_eq!(world.conversation_globals.parameter, parameter);
    }
    assert_eq!(
        scripts.seen,
        [
            ("s".to_string(), 3),
            ("s".to_string(), 0x0001_0005),
            ("s".to_string(), -2)
        ]
    );
}

/// Scripts whose every run answers `answer`, recording each run's owner and the globals it saw.
struct Answers {
    answer: Result<Option<i32>, String>,
    runs: Vec<(String, u32, ConversationGlobals)>,
}
impl Answers {
    fn new(answer: Result<Option<i32>, String>) -> Self {
        Answers {
            answer,
            runs: Vec::new(),
        }
    }
}
impl Scripts for Answers {
    fn run(&mut self, world: &mut World, name: &str, owner: u32) -> Result<Option<i32>, String> {
        self.runs.push((name.to_string(), owner, world.conversation_globals));
        self.answer.clone()
    }
    fn plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: u32) -> bool {
        false
    }
    fn set_plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: bool, _: u32) {}
    fn release_look_at(&mut self, _: &mut World, _: u32) -> Option<ReleaseShown> {
        None
    }
    fn deliver_now(&mut self, _: &mut World, _: u32, _: crate::scripting::events::EventData) {}
}

/// +0x210 is set to the condition's parameter before the script (0x007F0486), so the script sees it; with no script it
/// is set too; and it is left so after, not restored.
#[test]
fn run_line_condition_script_0x007f0420_sets_the_parameter_first_and_leaves_it() {
    let mut world = World::default();
    let mut scripts = Answers::new(Ok(Some(1)));
    assert!(script_holds(&mut world, &mut scripts, 0, &with_parameter("s", 7)));
    assert_eq!(scripts.runs[0].2.parameter, 7, "the script sees it");
    assert_eq!(world.conversation_globals.parameter, 7, "left so");
    assert!(script_holds(&mut world, &mut scripts, 0, &with_parameter("", 9)));
    assert_eq!(world.conversation_globals.parameter, 9, "set with no script");
    assert_eq!(scripts.runs.len(), 1);
}

/// +0x214 is the line's own ConversationLineAmbient (SETNZ at 0x007F04C7, stored at 0x007F04CA), set whether or not the
/// line has a script, and seen by the script.
#[test]
fn run_line_condition_script_0x007f0420_sets_the_lines_ambient_flag() {
    let mut world = World::default();
    let mut scripts = Answers::new(Ok(Some(1)));
    let ambient = |script: &str, ambient: bool| L {
        condition: scripted(script),
        ambient,
        ..L::default()
    };
    script_holds(&mut world, &mut scripts, 0, &ambient("s", true));
    assert!(scripts.runs[0].2.ambient, "the script sees it");
    script_holds(&mut world, &mut scripts, 0, &ambient("", false));
    assert!(!world.conversation_globals.ambient, "set with no script");
    script_holds(&mut world, &mut scripts, 0, &ambient("", true));
    assert!(world.conversation_globals.ambient, "set with no script");
}

/// An empty script name holds at once (`MOV AL,1` at 0x007F04E7), no script run.
#[test]
fn run_line_condition_script_0x007f0420_no_script_holds() {
    let mut world = World::default();
    let mut scripts = Answers::new(Ok(Some(0)));
    assert!(script_holds(&mut world, &mut scripts, 0, &with_parameter("", 0)));
    assert!(scripts.runs.is_empty());
}

/// The script runs for the owner (+0x28 pushed at 0x007F04F2); one that cannot be run (RunScript's answer not 1,
/// 0x007F0502) fails.
#[test]
fn run_line_condition_script_0x007f0420_runs_for_the_owner_and_an_unrunnable_one_fails() {
    let mut world = World::default();
    let mut ran = Answers::new(Ok(Some(1)));
    assert!(script_holds(&mut world, &mut ran, 42, &with_parameter("s", 0)));
    assert_eq!(ran.runs[0].1, 42);
    let mut missing = Answers::new(Err("no such script".into()));
    assert!(!script_holds(&mut world, &mut missing, 42, &with_parameter("s", 0)));
}

/// A script that ran holds only on an int return (GetReturnInteger 0x00A2D1B0, type 3 at 0x007F051D) other than 0
/// (SETNZ at 0x007F0528): a negative or large int holds, 0 and no int fail.
#[test]
fn run_line_condition_script_0x007f0420_holds_only_on_a_non_zero_int() {
    let mut world = World::default();
    let holds =
        |world: &mut World, answer| script_holds(world, &mut Answers::new(Ok(answer)), 0, &with_parameter("s", 0));
    assert!(holds(&mut world, Some(1)));
    assert!(holds(&mut world, Some(-1)));
    assert!(holds(&mut world, Some(0x0001_0000)));
    assert!(!holds(&mut world, Some(0)));
    assert!(!holds(&mut world, None));
}

/// A line without a condition struct answers 0 (`JZ` at 0x007EF920 to `XOR EAX,EAX` at 0x007EF959): what an earlier
/// line's condition left is overwritten with 0.
#[test]
fn get_line_condition_script_parameter_0x007ef8e0_a_line_without_a_condition_gives_zero() {
    let mut world = World::default();
    let mut scripts = SeesParameter::default();
    assert!(script_holds(&mut world, &mut scripts, 0, &with_parameter("s", 9)));
    let l = L::default();
    assert_eq!(l.condition.parameter, 0);
    assert!(script_holds(&mut world, &mut scripts, 0, &l));
    assert_eq!(world.conversation_globals.parameter, 0);
}

/// A condition struct without the parameter field answers ReadDword's default, 0 (stored at 0x007EF930): its script
/// runs seeing 0, not what an earlier line's condition left.
#[test]
fn get_line_condition_script_parameter_0x007ef8e0_a_condition_without_the_field_gives_zero() {
    let mut world = World::default();
    let mut scripts = SeesParameter::default();
    assert!(script_holds(&mut world, &mut scripts, 0, &with_parameter("first", 9)));
    assert!(script_holds(
        &mut world,
        &mut scripts,
        0,
        &L {
            condition: scripted("second"),
            ..L::default()
        }
    ));
    assert_eq!(scripts.seen, [("first".to_string(), 9), ("second".to_string(), 0)]);
    assert_eq!(world.conversation_globals.parameter, 0);
}

/// The parameter is read without the script (0x007EF8E0 reads 0x2FB0 and 0x3010 only): a condition naming no script
/// still leaves its parameter, and none is run.
#[test]
fn get_line_condition_script_parameter_0x007ef8e0_a_condition_without_a_script_still_gives_its_parameter() {
    let mut world = World::default();
    let mut scripts = SeesParameter::default();
    assert!(script_holds(&mut world, &mut scripts, 0, &with_parameter("", -7)));
    assert_eq!(world.conversation_globals.parameter, -7);
    assert!(scripts.seen.is_empty());
}

/// Taking the reply `reply` from an NPC line in `world`, as [`steps_taking`] does: what the conversation's owner 7 runs
/// and sets.
fn steps_taking_in(world: &mut World, reply: L) -> Vec<Step> {
    let mut log = Log::default();
    let npc = L {
        children: vec![1],
        ..L::default()
    };
    let reply = L { player: true, ..reply };
    let lines = [Some(npc), Some(reply)];
    {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        advance(world, &mut log, 7, &lines, &mut said, 0, Answer::Reply(1))
    };
    log.0
}

/// A reply whose action runs `script` with `parameter`.
fn acting_with(script: &str, parameter: i32) -> L {
    L {
        action: C {
            script: script.into(),
            parameter,
            ..C::default()
        },
        ..L::default()
    }
}

/// The parameter each script run in `steps` saw.
fn parameters_seen(steps: &[Step]) -> Vec<i32> {
    steps
        .iter()
        .filter_map(|s| match s {
            Step::Ran(_, _, globals) => Some(globals.parameter),
            Step::Set(..) => None,
        })
        .collect()
}

/// `GetLineActionScriptParameter` (0x007EFBA0) answers the action struct's 0x3010 dword: `RunLineAction` (0x007F0560)
/// leaves it for the action's script, which sees it as it runs, and it stays after.
#[test]
fn get_line_action_script_parameter_0x007efba0_the_actions_script_sees_its_parameter() {
    let mut world = World::default();
    let steps = steps_taking_in(&mut world, acting_with("act", 3));
    assert_eq!(ran(&steps), [("act".to_string(), 7)]);
    assert_eq!(parameters_seen(&steps), [3]);
    assert_eq!(world.conversation_globals.parameter, 3);
}

/// A line without an action struct answers 0 (`JZ` at 0x007EFBE0 to `XOR EAX,EAX` at 0x007EFC19): what an earlier
/// line left is overwritten with 0.
#[test]
fn get_line_action_script_parameter_0x007efba0_a_line_without_an_action_gives_zero() {
    let mut world = World::default();
    steps_taking_in(&mut world, acting_with("first", 9));
    assert_eq!(world.conversation_globals.parameter, 9);
    let l = L::default();
    assert_eq!(l.action.parameter, 0);
    assert!(steps_taking_in(&mut world, l).is_empty());
    assert_eq!(world.conversation_globals.parameter, 0);
}

/// An action struct without the parameter field answers ReadDword's default, 0 (stored at 0x007EFBF0): its script
/// runs seeing 0, not what an earlier line's action left.
#[test]
fn get_line_action_script_parameter_0x007efba0_an_action_without_the_field_gives_zero() {
    let mut world = World::default();
    steps_taking_in(&mut world, acting_with("first", 9));
    let steps = steps_taking_in(
        &mut world,
        L {
            action: scripted("second"),
            ..L::default()
        },
    );
    assert_eq!(ran(&steps), [("second".to_string(), 7)]);
    assert_eq!(parameters_seen(&steps), [0]);
    assert_eq!(world.conversation_globals.parameter, 0);
}

/// The whole dword is answered (ReadDword 0x004E4300's EAX, returned as it is at 0x007EFC16): a parameter past 16
/// bits is kept and a negative one stays negative.
#[test]
fn get_line_action_script_parameter_0x007efba0_the_script_sees_the_whole_dword() {
    let mut world = World::default();
    for parameter in [0x0001_0005, -2] {
        let steps = steps_taking_in(&mut world, acting_with("s", parameter));
        assert_eq!(parameters_seen(&steps), [parameter]);
        assert_eq!(world.conversation_globals.parameter, parameter);
    }
}

/// The parameter is the action struct's (`PUSH 0x2FB1` at 0x007EFBB5), not the condition's (0x2FB0): a parameter only
/// the condition carries is not the one the action's script sees.
#[test]
fn get_line_action_script_parameter_0x007efba0_reads_the_action_not_the_condition() {
    let mut world = World::default();
    let steps = steps_taking_in(
        &mut world,
        L {
            condition: C {
                parameter: 5,
                ..C::default()
            },
            action: C {
                script: "act".into(),
                parameter: 2,
                ..C::default()
            },
            ..L::default()
        },
    );
    assert_eq!(parameters_seen(&steps), [2]);
    assert_eq!(world.conversation_globals.parameter, 2);
}

/// The parameter is read without the script (0x007EFBA0 reads 0x2FB1 and 0x3010 only): an action naming no script
/// still leaves its parameter, and none is run.
#[test]
fn get_line_action_script_parameter_0x007efba0_an_action_without_a_script_still_gives_its_parameter() {
    let mut world = World::default();
    let steps = steps_taking_in(&mut world, acting_with("", -7));
    assert!(steps.is_empty());
    assert_eq!(world.conversation_globals.parameter, -7);
}

/// Conversation::Start's probe (0x007F2210, PlayLine 0x007F1EF0 with +0x3C = -1): a blank opening with worded replies refuses
/// the conversation; a blank one with none is spoken (its action run, its own start switches not applied) and the probe goes
/// on to the line below. Covers 0x007F1F2B (the probe's branch, no switches), 0x007F1F76/0x007F1F82 (passed over), 0x007F2177
/// (the action), and OfferReplies' worded replies leaving +0x3C at -1.
#[test]
fn a_blank_opening_with_worded_replies_is_refused() {
    let mut world = World::default();
    let mut scripts = Recorder::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let guard = world.add(ObjectType::Creature, "guard", "g", area, Vec3::ZERO);
    let empty = |t: u32| t == 0;
    let worded = vec![Some(npc(&[1])), Some(reply(&[]))];
    let refused = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: 0,
        };
        probe_start(&mut world, &mut scripts, owner, &worded, &[0], &mut said, empty)
    };
    assert_eq!(refused, StartProbe::Refused);
    let mut blank = npc(&[1]);
    blank.action = scripted("yes");
    blank.switches = vec![("guard".into(), 3)];
    let shown = L { text: 5, ..npc(&[]) };
    let lines = vec![Some(blank), Some(shown)];
    let mut passed = 0;
    let found = {
        let mut said = Spoken {
            used: HashSet::new(),
            passed: std::mem::take(&mut passed),
        };
        let probe = probe_start(&mut world, &mut scripts, owner, &lines, &[0], &mut said, empty);
        passed = said.passed;
        probe
    };
    assert_eq!(found, StartProbe::Opening(1));
    assert_eq!(scripts.ran, ["yes"], "the blank line's action ran");
    assert!(world.get(guard).unwrap().active, "its start switches did not");
    assert_eq!(passed, 0, "an opening shown sets the count to 0");
}

/// A live, active creature for BEGINCONVERSATION to ask.
fn live_target(world: &mut World) -> u32 {
    let target = world.add(ObjectType::Creature, "t", "t", 0, Vec3::ZERO);
    world.set_dead_for_test(target, false);
    target
}

/// BEGINCONVERSATION (0x0065D9A0): the target as its own initiator (the `CMP` at 0x0065DA99) stands for the controlled
/// creature (`GetControlledCreatureId` 0x005D5CA0, called at 0x0065DAA5).
#[test]
fn begin_conversation_0x0065d9a0_target_as_initiator_is_the_controlled_creature() {
    let mut world = World::default();
    let target = live_target(&mut world);
    assert_ne!(target, crate::game::party::selection::controlled(&world));
    assert_eq!(
        begin_conversation_initiator(&world, target, target),
        Some(crate::game::party::selection::controlled(&world))
    );
}

/// BEGINCONVERSATION (0x0065D9A0): any other initiator is passed on as given (0x0065DADE).
#[test]
fn begin_conversation_0x0065d9a0_passes_another_initiator_as_given() {
    let mut world = World::default();
    let target = live_target(&mut world);
    let other = live_target(&mut world);
    assert_eq!(begin_conversation_initiator(&world, other, target), Some(other));
    assert_eq!(begin_conversation_initiator(&world, 77, target), Some(77));
}

/// BEGINCONVERSATION (0x0065D9A0): a target `GetObjectById` (0x005D5BE0) does not find asks nothing (the `JZ` at
/// 0x0065DAC2): an id naming nothing, and an area or the module, whose slot 0x18 answers null, active or not.
#[test]
fn begin_conversation_0x0065d9a0_a_target_get_object_by_id_misses_asks_nothing() {
    let mut world = World::default();
    let target = live_target(&mut world);
    assert_eq!(begin_conversation_initiator(&world, target, target + 1000), None);
    let module = world.module();
    let area = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
    world.set_dead_for_test(area, false);
    world.set_dead_for_test(module, false);
    assert!(world.get(area).unwrap().is_active());
    assert_eq!(begin_conversation_initiator(&world, target, area), None);
    assert_eq!(begin_conversation_initiator(&world, target, module), None);
}

/// BEGINCONVERSATION (0x0065D9A0): an inactive target (`IsActive`, slot 0x6C of +0x70, the `JZ` at 0x0065DAD1) asks nothing.
#[test]
fn begin_conversation_0x0065d9a0_an_inactive_target_asks_nothing() {
    let mut world = World::default();
    let target = live_target(&mut world);
    world.get_mut(target).unwrap().active = false;
    assert_eq!(begin_conversation_initiator(&world, 77, target), None);
}

/// BEGINCONVERSATION (0x0065D9A0): a dead target (`ForScript_IsDead` 0x00695300, health at or below 0; the `JNZ` at
/// 0x0065DADC) asks nothing.
#[test]
fn begin_conversation_0x0065d9a0_a_dead_target_asks_nothing() {
    let mut world = World::default();
    let target = live_target(&mut world);
    world.set_dead_for_test(target, true);
    assert_eq!(begin_conversation_initiator(&world, 77, target), None);
}

/// BEGINCONVERSATION (0x0065D9A0): the name is cut at its first '.' (`find('.')` at 0x0065DA64, `Left` at 0x0065DA73);
/// one with no '.' is kept whole, an empty one stays empty.
#[test]
fn begin_conversation_0x0065d9a0_cuts_the_name_at_its_first_dot() {
    assert_eq!(conversation_name("den211_leliana.dlg"), "den211_leliana");
    assert_eq!(conversation_name("a.b.c"), "a");
    assert_eq!(conversation_name("plain"), "plain");
    assert_eq!(conversation_name(""), "");
}

/// `CCObject::BeginConversation` (0x006976B0): an empty name opens the target's own conversation (+0x3D8, 0x0069771C);
/// a name given is opened as it is (0x0069772E).
#[test]
fn begin_conversation_0x0065d9a0_an_empty_name_opens_the_targets_own() {
    let mut world = World::default();
    let target = live_target(&mut world);
    world.get_mut(target).unwrap().strings.insert("dialog", "own".into());
    assert_eq!(conversation_to_open(&world, target, ""), "own");
    assert_eq!(conversation_to_open(&world, target, "other"), "other");
}

/// A conversation's header as `HasConvHeader` (0x007EF150) reads it, padded with zeros to `len` bytes.
fn conv_file(len: usize) -> Vec<u8> {
    let mut file = b"GFF V4.0PC  CONVV0.1".to_vec();
    file.resize(len, 0);
    file
}

/// `HasConvHeader` (0x007EF150): "GFF ", "V4.0" at 0 and 4, "CONV", "V0.1" at 12 and 16, past 0x1C bytes, is a conversation.
#[test]
fn has_conv_header_0x007ef150_a_full_header_is_a_conversation() {
    assert!(has_conv_header(&conv_file(0x40)));
}

/// `HasConvHeader` (0x007EF150): the length must be above 0x1C (JBE at 0x007EF15A): 0x1C bytes are refused, 0x1D taken.
#[test]
fn has_conv_header_0x007ef150_needs_more_than_0x1c_bytes() {
    assert!(!has_conv_header(&conv_file(0x1C)));
    assert!(has_conv_header(&conv_file(0x1D)));
    assert!(!has_conv_header(&conv_file(0x14)));
}

/// `HasConvHeader` (0x007EF150): the GFF magic and version are checked (0x007EF15C, 0x007EF164).
#[test]
fn has_conv_header_0x007ef150_checks_the_gff_magic_and_version() {
    let mut file = conv_file(0x20);
    file[0..4].copy_from_slice(b"GFX ");
    assert!(!has_conv_header(&file));
    let mut file = conv_file(0x20);
    file[4..8].copy_from_slice(b"V3.2");
    assert!(!has_conv_header(&file));
}

/// `HasConvHeader` (0x007EF150): the file type and its version are checked (0x007EF16D, 0x007EF176).
#[test]
fn has_conv_header_0x007ef150_checks_the_file_type_and_version() {
    let mut file = conv_file(0x20);
    file[12..16].copy_from_slice(b"UTC ");
    assert!(!has_conv_header(&file));
    let mut file = conv_file(0x20);
    file[16..20].copy_from_slice(b"V0.2");
    assert!(!has_conv_header(&file));
}

/// `HasConvHeader` (0x007EF150) reads no word at 8: the platform may be anything.
#[test]
fn has_conv_header_0x007ef150_ignores_the_platform() {
    for platform in [b"PC  ", b"\0\0\0\0", b"X360", b"zzzz"] {
        let mut file = conv_file(0x20);
        file[8..12].copy_from_slice(platform);
        assert!(has_conv_header(&file));
    }
}

/// `HasConvHeader` (0x007EF150): no data is no conversation (0x007EF154).
#[test]
fn has_conv_header_0x007ef150_no_data_is_no_conversation() {
    assert!(!has_conv_header(&[]));
}

/// `Conversation::Open` (0x007EF310): an empty name opens nothing, and no resource is looked up (0x007EF33E).
#[test]
fn open_0x007ef310_an_empty_name_opens_nothing() {
    let mut asked = Vec::new();
    let opened = open("", |r| {
        asked.push(r.to_string());
        Some(conv_file(0x20))
    });
    assert!(opened.is_none());
    assert!(asked.is_empty());
}

/// `Conversation::Open` (0x007EF310): a name with no ".dlg" in it is looked up with ".dlg" appended (0x007EF378).
#[test]
fn open_0x007ef310_appends_dlg_to_a_bare_name() {
    let mut asked = Vec::new();
    let opened = open("bhm_tower", |r| {
        asked.push(r.to_string());
        Some(conv_file(0x20))
    });
    assert!(opened.is_some());
    assert_eq!(asked, vec!["bhm_tower.dlg".to_string()]);
}

/// `Conversation::Open` (0x007EF310): ".dlg" found anywhere in the name (Find at 0x007EF368, not a suffix test) keeps it
/// as given; the search is case-sensitive, so ".DLG" still gets ".dlg".
#[test]
fn open_0x007ef310_a_name_holding_dlg_anywhere_is_kept() {
    for (name, resource) in [("a.dlg", "a.dlg"), ("a.dlg_old", "a.dlg_old"), ("a.DLG", "a.DLG.dlg")] {
        let mut asked = Vec::new();
        open(name, |r| {
            asked.push(r.to_string());
            None
        });
        assert_eq!(asked, vec![resource.to_string()], "{name}");
    }
}

/// `Conversation::Open` (0x007EF310): a resource not found opens nothing (0x007EF3B3).
#[test]
fn open_0x007ef310_a_missing_resource_opens_nothing() {
    assert!(open("missing", |_| None).is_none());
}

/// `Conversation::Open` (0x007EF310): a found resource opens exactly when `HasConvHeader` (0x007EF150, called at
/// 0x007EF3CF) takes its bytes, and those bytes are what opens.
#[test]
fn open_0x007ef310_a_found_resource_opens_by_its_header() {
    let good = conv_file(0x20);
    assert_eq!(open("a", |_| Some(good.clone())), Some(good));
    let mut wrong_type = conv_file(0x20);
    wrong_type[12..16].copy_from_slice(b"UTC ");
    assert!(open("a", |_| Some(wrong_type)).is_none());
    assert!(open("a", |_| Some(conv_file(0x1C))).is_none());
    assert!(open("a", |_| Some(Vec::new())).is_none());
}

#[test]
fn opening_and_ending_a_conversation() {
    let mut file = b"GFF V4.0\0\0\0\0CONVV0.1".to_vec();
    file.resize(0x20, 0);
    assert!(has_conv_header(&file));
    assert!(!has_conv_header(&file[..0x1C]));
    file[12] = b'X';
    assert!(!has_conv_header(&file));
    assert_eq!(dlg_resource_name("bhm_tower").as_deref(), Some("bhm_tower.dlg"));
    assert_eq!(dlg_resource_name("a.dlg").as_deref(), Some("a.dlg"));
    assert_eq!(dlg_resource_name(""), None);
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    let before = world.queue_len();
    world.take_raised_now();
    // A delivery at once (`AIMaster::DeliverNow`, the CALL in 0x007F26F0): made in the call, nothing queued.
    send_ambient_continue(&mut crate::scripting::commands::Functions::new(&mut world), c);
    assert_eq!(world.queue_len(), before);
    assert_eq!(world.take_raised_now().len(), 1);
    send_ambient_continue(
        &mut crate::scripting::commands::Functions::new(&mut world),
        crate::scripting::value::OBJECT_INVALID,
    );
    assert_eq!(world.queue_len(), before);
    assert!(world.take_raised_now().is_empty(), "no creature, no event");
}

/// `HandleMessage_SelectResponseMessage` 0x0068D050: once the mode is finished (+0x2BC, the JNZ at 0x0068D0A0) a reply
/// chosen is refused before anything else is looked at, a worded one in range with the cut flag set too.
#[test]
fn handle_select_response_message_0x0068d050_refuses_once_the_mode_is_finished() {
    assert!(!handle_select_response_message(true, 0.0, false, &[Some(true)], 0));
    assert!(!handle_select_response_message(true, 0.0, true, &[Some(true)], 0));
    assert!(handle_select_response_message(false, 0.0, false, &[Some(true)], 0));
}

/// `ReadFromSave` (0x006FED90): every saved element is pushed onto the queue +0x34 once (0x006FEEE6), so the queue taken
/// later holds each position of the saved list exactly once.
#[test]
fn read_from_save_0x006fed90_queues_every_saved_bark_once() {
    for n in 1..=7 {
        let mut order = restore_order(n);
        order.sort_unstable();
        assert_eq!(order, (0..n).collect::<Vec<_>>(), "{n} saved");
    }
}

/// `ReadFromSave` (0x006FED90) pushes in the save's order; `Update` (0x006FF570) takes the queue with `SwapRemoveAt(0)`:
/// the first saved, then the last moved into the front each time.
#[test]
fn read_from_save_0x006fed90_is_taken_first_then_from_the_back() {
    assert_eq!(restore_order(5), [0, 4, 3, 2, 1]);
    assert_eq!(restore_order(2), [0, 1]);
    assert_eq!(restore_order(1), [0]);
}

/// `ReadFromSave` (0x006FED90): an empty saved list (count 0, 0x006FEDF5) queues nothing.
#[test]
fn read_from_save_0x006fed90_with_no_barks_queues_nothing() {
    assert!(restore_order(0).is_empty());
}

fn arm_bark(owner: u32, participants: &[u32], started: f64) -> ActiveBark<'_> {
    ActiveBark {
        owner,
        participants,
        started,
    }
}

/// A world with the hero at the origin of an area, and that area.
fn arm_world() -> (World, u32) {
    let mut world = World::default();
    let module = world.module();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
    if let Some(h) = world.get_mut(hero) {
        h.area = area;
        h.position = Vec3::ZERO;
    }
    (world, area)
}

/// `Arm` (0x006FF190): in dialogue mode (4, 0x006FF1E9), unfinished (0x006FF206), a speaker `IsParticipant` (0x0068CC30)
/// names is refused (0x006FF225, `xor al, al` at 0x006FF227) before the walk: no entry is ended, not even an older one
/// of the speaker's.
#[test]
fn arm_0x006ff190_refuses_a_participant_of_the_running_dialogue() {
    let (mut w, area) = arm_world();
    let speaker = w.add(ObjectType::Creature, "s", "s", area, Vec3::new(1.0, 0.0, 0.0));
    w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Dialog);
    w.frozen.insert(speaker);
    let in_dialogue = speaker_in_dialogue(&w, speaker);
    assert!(in_dialogue);
    let older = [arm_bark(speaker, &[], 0.0)];
    assert_eq!(
        arm_ambient_dialog(in_dialogue, speaker, 9, 1.0, &older, true),
        (Request::Refused, vec![])
    );
}

/// `Arm` (0x006FF190): the dialogue refusal needs both the mode 4 (0x006FF1EC) and a participant (0x006FF225 `jz`): a
/// speaker not in the running conversation, or a listed one outside dialogue mode, goes on to the entries.
#[test]
fn arm_0x006ff190_refuses_only_participants_and_only_in_dialogue() {
    let (mut w, area) = arm_world();
    let listed = w.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
    let stranger = w.add(ObjectType::Creature, "s", "s", area, Vec3::ZERO);
    w.frozen.insert(listed);
    w.enter_mode(crate::gui::GameMode::Explore);
    assert!(!speaker_in_dialogue(&w, listed), "explore");
    w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Cutscene);
    assert!(!speaker_in_dialogue(&w, listed), "a cutscene");
    w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Dialog);
    assert!(!speaker_in_dialogue(&w, stranger));
    assert!(speaker_in_dialogue(&w, listed));
    let older = [arm_bark(stranger, &[], 0.0)];
    assert_eq!(
        arm_ambient_dialog(speaker_in_dialogue(&w, stranger), stranger, 9, 1.0, &older, true),
        (Request::Plays, vec![0])
    );
}

/// `Arm` (0x006FF190) asks `IsParticipant` (0x0068CC30), which names nothing while the dialogue mode is being left (+0x308,
/// 0x0068CC32): a bark begun in the conversation's end action is not refused by it.
#[test]
fn arm_0x006ff190_does_not_refuse_while_the_dialogue_is_left() {
    let (mut w, area) = arm_world();
    let speaker = w.add(ObjectType::Creature, "s", "s", area, Vec3::ZERO);
    w.switch_mode_at_once(crate::gui::GameMode::Explore, true);
    w.switch_mode_at_once(crate::gui::GameMode::Dialog, true);
    w.frozen.insert(speaker);
    assert!(speaker_in_dialogue(&w, speaker));
    let mut during = None;
    w.leave_dialogue_with(|w| during = Some(speaker_in_dialogue(w, speaker)));
    assert_eq!(during, Some(false));
}

/// `Arm` (0x006FF190): the entry keyed by our own owner (key == entry+0, 0x006FF2EE) is passed over, though it is the
/// speaker's and newer.
#[test]
fn arm_0x006ff190_passes_over_its_own_entry() {
    let own = [arm_bark(9, &[1], 5.0)];
    assert_eq!(
        arm_ambient_dialog(false, 1, 9, 1.0, &own, true),
        (Request::Plays, vec![])
    );
}

/// `Arm` (0x006FF190): another entry is the speaker's when keyed by it (0x006FF2FD) or when its conversation has it as a
/// participant (`HasParticipant` 0x007F0930, 0x006FF305); an older one of either kind is ended, one of neither left.
#[test]
fn arm_0x006ff190_takes_the_speakers_entries_by_key_or_participant() {
    let others = [arm_bark(1, &[], 0.5), arm_bark(5, &[1], 0.5), arm_bark(6, &[2, 3], 0.5)];
    assert_eq!(
        arm_ambient_dialog(false, 1, 9, 1.0, &others, true),
        (Request::Plays, vec![0, 1])
    );
}

/// `Arm` (0x006FF190): an entry of the speaker made at our time or later (+0x18, `test ah, 5; jp` at 0x006FF31D, the
/// equal included) refuses.
#[test]
fn arm_0x006ff190_refuses_for_a_newer_or_same_time_entry() {
    assert_eq!(
        arm_ambient_dialog(false, 1, 9, 1.0, &[arm_bark(1, &[], 1.0)], true).0,
        Request::Refused,
        "same time"
    );
    assert_eq!(
        arm_ambient_dialog(false, 1, 9, 1.0, &[arm_bark(4, &[1], 2.0)], true).0,
        Request::Refused,
        "later"
    );
}

/// `Arm` (0x006FF190): an older entry of the speaker is ended (`EndEntry(key, 1)` 0x006FF32A) and the walk goes on; one
/// ended before a later refusal stays ended.
#[test]
fn arm_0x006ff190_ends_older_entries_even_before_a_refusal() {
    let others = [arm_bark(2, &[1], 0.5), arm_bark(3, &[1], 0.25), arm_bark(1, &[], 3.0)];
    assert_eq!(
        arm_ambient_dialog(false, 1, 9, 1.0, &others, true),
        (Request::Refused, vec![0, 1])
    );
    assert_eq!(
        arm_ambient_dialog(false, 1, 9, 1.0, &others[..2], true),
        (Request::Plays, vec![0, 1])
    );
}

/// `Arm` (0x006FF190): past the walk the entry is armed for a creature speaker in the hero's area at most
/// [`BARK_RANGE`] away (0x006FF3CD `test ah, 0x41; jp`, exactly the range included).
#[test]
fn arm_0x006ff190_arms_within_range_in_the_heros_area() {
    let (mut w, area) = arm_world();
    let at_range = w.add(ObjectType::Creature, "r", "r", area, Vec3::new(BARK_RANGE, 0.0, 0.0));
    let close = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(0.0, 3.0, 4.0));
    assert!(near_hero(&w, at_range));
    assert!(near_hero(&w, close));
    let near = near_hero(&w, at_range);
    assert_eq!(
        arm_ambient_dialog(false, at_range, 9, 0.0, &[], near),
        (Request::Plays, vec![])
    );
}

/// `Arm` (0x006FF190): with no entries (+0x10 zero, 0x006FF232) and no dialogue the walk is skipped: the answer is the
/// range test's alone, true either way, nothing ended.
#[test]
fn arm_0x006ff190_with_no_entries_rests_on_the_range_alone() {
    assert_eq!(
        arm_ambient_dialog(false, 1, 9, 0.0, &[], true),
        (Request::Plays, vec![])
    );
    assert_eq!(
        arm_ambient_dialog(false, 1, 9, 0.0, &[], false),
        (Request::Silent, vec![])
    );
}

/// `Arm` (0x006FF190): a speaker not there (0x006FF35C), not a creature (vslot 0x18 null, 0x006FF36F), in another area
/// (0x006FF397) or beyond [`BARK_RANGE`] leaves the entry unarmed, and `Arm` still answers true (0x006FF53E).
#[test]
fn arm_0x006ff190_answers_true_unarmed_out_of_reach() {
    let (mut w, area) = arm_world();
    let module = w.module();
    let elsewhere = w.add(ObjectType::Area, "b", "b", module, Vec3::ZERO);
    let beyond = w.add(
        ObjectType::Creature,
        "f",
        "f",
        area,
        Vec3::new(BARK_RANGE + 0.5, 0.0, 0.0),
    );
    let other_area = w.add(ObjectType::Creature, "o", "o", elsewhere, Vec3::new(1.0, 0.0, 0.0));
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(1.0, 0.0, 0.0));
    let missing = crate::scripting::value::OBJECT_INVALID;
    for speaker in [beyond, other_area, placeable, missing] {
        let near = near_hero(&w, speaker);
        assert!(!near, "{speaker}");
        assert_eq!(
            arm_ambient_dialog(false, speaker, 9, 0.0, &[], near),
            (Request::Silent, vec![]),
            "{speaker}"
        );
    }
}

/// `Conversation::Start` (0x007F2210) with +0x40 set, as `Update` (0x006FF570) restores: the first line of that text, a
/// player's as well as an NPC's; a line the list lacks matches nothing; no line of that text, no start.
#[test]
fn update_0x006ff570_restarts_at_the_first_line_of_the_saved_text() {
    assert_eq!(start_line_of_text([Some(5), Some(9), Some(9)], 9), Some(1));
    assert_eq!(start_line_of_text([None, Some(9)], 9), Some(1));
    assert_eq!(start_line_of_text([Some(5), Some(6)], 9), None);
    assert_eq!(start_line_of_text(Vec::<Option<u32>>::new(), 9), None);
}

/// `Start` (0x007F2210) with a start strref breaks out of its walk at the first line of that text (`jnz 0x007F22D5` at
/// 0x007F22C8): of several lines with it, the earliest in the list is the start line, whatever comes after.
#[test]
fn start_0x007f2210_a_start_strref_takes_the_first_line_of_its_text() {
    assert_eq!(start_line_of_text([Some(9), Some(9)], 9), Some(0));
    assert_eq!(
        start_line_of_text([Some(1), Some(2), Some(9), Some(3), Some(9)], 9),
        Some(2)
    );
}

/// `Start` (0x007F2210) compares only each line's text strref (`cmp ecx, [edi+0x40]` at 0x007F22B7): a player's line
/// of the text is the start line as an NPC's would be.
#[test]
fn start_0x007f2210_a_start_strref_finds_a_players_line_too() {
    let lines = vec![
        Some(L { text: 4, ..npc(&[1]) }),
        Some(L { text: 9, ..reply(&[2]) }),
        Some(L { text: 9, ..npc(&[]) }),
    ];
    let at = start_line_of_text(lines.iter().map(|l| l.as_ref().map(|l| l.text)), 9);
    assert_eq!(at, Some(1));
    assert!(line_at(&lines, 1).unwrap().player);
}

/// `Start` (0x007F2210): a start strref no line's text has leaves +0x3C at -1 (`cmp edi, -1; jz` at 0x007F22DC), no start.
#[test]
fn start_0x007f2210_a_start_strref_no_line_has_is_no_start() {
    assert_eq!(start_line_of_text([Some(1), Some(2), None], 9), None);
}

/// `Start` (0x007F2210) without a start strref: the first available start that is not passed over (worded) becomes the
/// opening (+0x3C, PlayLine's keep at 0x007F1F92), not played by the probe: its action is not run, none of its switches
/// apply, and it is not marked spoken; `PlayStartLine` plays it later.
#[test]
fn start_0x007f2210_the_opening_found_is_not_played() {
    let (mut world, _, owner, a, b) = switch_world();
    let mut scripts = Recorder::default();
    let opening = L {
        text: 5,
        visibility: 1,
        action: scripted("yes"),
        switches: vec![("a".into(), 1), ("a".into(), 2), ("b".into(), 3), ("b".into(), 4)],
        ..npc(&[])
    };
    let mut once = HashSet::new();
    let probe = {
        let mut said = Spoken {
            used: std::mem::take(&mut once),
            passed: 0,
        };
        let probe = probe_start(
            &mut world,
            &mut scripts,
            owner,
            &[Some(opening)],
            &[0],
            &mut said,
            |t| t == 0,
        );
        once = said.used;
        probe
    };
    assert_eq!(probe, StartProbe::Opening(0));
    assert!(scripts.ran.is_empty(), "{:?}", scripts.ran);
    assert_eq!(actives(&world, &[a, b]), [false, true]);
    assert!(once.is_empty());
}

/// Contracts of the dialogue mode, through core's public API (the exe's address in each name).
mod conversation_tests {
    use crate::game_modes::staging::{LINE_LEAD, LineTimer, cut_line_length, line_length};
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::scripting::commands::names::CLEAR_AMBIENT_DIALOGS;
    use crate::world::World;
    use crate::{gui::GameMode, scripting::commands::Functions};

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
        w.party_state.selection.put(&[w.hero()]);
        w.plot_actions.load_table([(1, 1)]);
        // Only a shown action counts down (UpdateCooldowns 0x006FC7B0 walks the shown list, 0x006FC7F2).
        w.plot_actions.set_state(1, 1);
        w.plot_actions.set_set(1);
        w.plot_actions.set_plot_action_cooldown(1, 10.0, 7, 0, 0, "");
        let left = |w: &World| w.plot_actions.cooldowns[&1].remaining;
        for mode in [GameMode::Loading, GameMode::Gui, GameMode::PartyPicker] {
            w.switch_mode_at_once(mode, true);
            Functions::new(&mut w).update_module(1.0);
            assert_eq!(left(&w), 10.0, "{mode:?} does not update the module");
        }
        for mode in [GameMode::Explore, GameMode::Dialog, GameMode::Cutscene] {
            w.switch_mode_at_once(mode, true);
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
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.keep_out.around(Vec3::ZERO, Vec3::new(4.0, 2.0, 0.0));
        // A walker 3 m from the box's edge, walking in, is held and kept (KeepWalkerOutOfConversation 0x007A3B90); held again after its
        // state left 4 it is still one entry.
        assert!(w.keep_out.keep_walker_out_of_conversation(
            true,
            Some(0),
            7,
            Vec2::new(-3.0, 1.0),
            Vec2::new(1.0, 0.0),
            1.5
        ));
        assert!(w.keep_out.keep_walker_out_of_conversation(
            true,
            Some(0),
            7,
            Vec2::new(-3.0, 1.0),
            Vec2::new(1.0, 0.0),
            1.5
        ));
        w.leave_dialogue();
        assert_eq!(w.take_released_walkers(), [7]);
        // A later conversation keeps nobody, and its leave still answers the first one's walker.
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.keep_out.around(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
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
        use crate::game_modes::staging::dialogue_shot;
        let swing = 15f32.to_radians();
        let eyes = Some(Vec3::new(0.0, 0.0, 1.7));
        // The partner 0.5 mm off in x: under the threshold, the unit x whatever its direction.
        let (from, _) = dialogue_shot(
            Vec3::ZERO,
            Vec3::new(0.0, 1.0, 0.0),
            eyes,
            Some(Vec3::new(0.0005, 0.0, 0.0)),
        );
        assert!((from.x - 0.9 * swing.cos()).abs() < 1e-5 && (from.y - 0.9 * swing.sin()).abs() < 1e-5);
        // The partner 2 mm off in -y: over it, normalised, so the camera stands along -y.
        let (from, _) = dialogue_shot(
            Vec3::ZERO,
            Vec3::new(0.0, 1.0, 0.0),
            eyes,
            Some(Vec3::new(0.0, -0.002, 0.0)),
        );
        assert!(from.y < 0.0);
        // No partner: along the facing. No creature: 90 per cent of the way, from 1 m up.
        let (from, _) = dialogue_shot(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), eyes, None);
        assert!((from.x - 0.9 * swing.cos()).abs() < 1e-5);
        let (from, _) = dialogue_shot(
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 0.0),
            None,
            Some(Vec3::new(10.0, 0.0, 0.0)),
        );
        assert!((from.x - 9.0 * swing.cos()).abs() < 1e-4 && (from.z - 1.0).abs() < 1e-6);
    }

    /// 0x0069465D (`GameMode::Update`): the frame tail runs `LodManager::Update` only where the mode's slot 0x44 says so: the dialogue
    /// mode's while no movie plays (0x00692200), the loading mode's by its byte +0x14B (0x006C58E0), every other mode's always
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
        assert_eq!(w.game_mode_controller.mode(), GameMode::Loading);
        assert!(
            !w.should_update_lod(false),
            "the enter clears the gate: no LOD pass early in a load"
        );
        w.set_loading_lod();
        assert!(w.should_update_lod(false), "a load step has set it");
        w.switch_mode_at_once(GameMode::Explore, true);
        assert!(w.should_update_lod(false), "every other mode's slot is true");
        w.begin_loading(2);
        assert!(!w.should_update_lod(false), "the next enter clears it again");
    }

    /// `Conversation::ResolveObjectTag` 0x007F2D80 (0x007F2F66, `cmp vector[index], ownerId`): a `HENCHMAN_<n>` tag naming the
    /// conversation's own owner answers none (-1), and the member otherwise.
    #[test]
    fn resolve_object_tag_0x007f2d80_answers_none_for_the_owner_in_the_index_form() {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().active = true;
        crate::game::party::membership::set_follower_state(&mut w, hero, 1);
        let member = crate::test_support::creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        crate::game::party::membership::set_follower_state(&mut w, member, 1);
        let order = crate::game::party::membership::members(&w);
        let at = order
            .iter()
            .position(|&m| m == member)
            .expect("the member is in the party");
        let tag = format!("HENCHMAN_{at}");
        assert_eq!(
            crate::conversation::tags::resolve_object_tag(&w, &tag, hero, false),
            Some(member)
        );
        assert_eq!(
            crate::conversation::tags::resolve_object_tag(&w, &tag, member, false),
            None
        );
    }

    /// `GameModeDialog::BeginConversation` 0x006913E0 -> `Vector3::Normalized` 0x00451A30: the owner is turned to the partner, and with
    /// the squared length of the way at 1e-6 or less (a partner 5e-4 m away) to `Normalized`'s (1, 0, 0), not left standing.
    #[test]
    fn begin_conversation_0x006913e0_faces_plus_x_on_the_partner() {
        use crate::game_modes::staging::{EntryStep, entry_steps};
        let steps = entry_steps(false, Some(Vec3::ZERO), Some(Vec3::new(2e-3, 0.0, 0.0)));
        assert!(steps.contains(&EntryStep::Face(Vec3::new(1.0, 0.0, 0.0))));
        let steps = entry_steps(false, Some(Vec3::ZERO), Some(Vec3::new(0.0, 5e-4, 0.0)));
        assert!(steps.contains(&EntryStep::Face(Vec3::new(1.0, 0.0, 0.0))));
        let steps = entry_steps(false, Some(Vec3::ZERO), Some(Vec3::new(0.0, 2.0, 0.0)));
        assert!(steps.contains(&EntryStep::Face(Vec3::new(0.0, 1.0, 0.0))));
    }

    /// `GameModeExplore::Leave` 0x00711480 (0x007114D1): leaving explore for the loading mode turns the tutorials off unless the load's
    /// kind is 3; an area transition (kind 7) does.
    #[test]
    fn explore_leave_0x00711480_tutorials_off_for_a_load_but_kind_3() {
        use crate::world::World;
        let mut world = World::default();
        world.interface.tutorials.enabled = true;
        world.begin_loading(7);
        assert!(!world.interface.tutorials.enabled);
        // The load's kind 3 leaves them as they are (0x007114D1 taken to 0x00711510).
        world.switch_mode_at_once(crate::gui::GameMode::Explore, true);
        assert!(world.interface.tutorials.enabled);
        world.begin_loading(3);
        assert!(world.interface.tutorials.enabled);
    }

    /// `ScriptCommand::CLEARAMBIENTDIALOGS` (0x006510F0) with a creature asks `Clear(id, 0, 1)` (0x006FF8E0; `id == -1` false
    /// at 0x0065111B, the flag 1 at 0x0065111E): that creature's barks alone, those it owns or takes part in, each ended
    /// with its face fade cut.
    #[test]
    fn clear_ambient_dialogs_0x006510f0_clears_one_creatures_barks() {
        use crate::conversation::ambient::BarkClear;
        use crate::scripting::value::Value::Object;
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let other = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        crate::test_support::call(&mut w, c, CLEAR_AMBIENT_DIALOGS, &[Object(c)]);
        assert_eq!(w.bark_clears, [BarkClear::of(c, true)]);
        let clear = w.bark_clears[0];
        assert!(clear.takes(c, &[]));
        assert!(clear.takes(other, &[other, c]));
        assert!(!clear.takes(other, &[other]));
    }

    /// `ScriptCommand::CLEARAMBIENTDIALOGS` (0x006510F0) with OBJECT_INVALID asks `Clear(-1, 1, 1)`: `all` set by the
    /// `SETZ` at 0x0065111B, so every bark ends (0x006FF997), each with its face fade cut.
    #[test]
    fn clear_ambient_dialogs_0x006510f0_clears_every_bark_for_object_invalid() {
        use crate::conversation::ambient::BarkClear;
        use crate::scripting::value::Value::Object;
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let other = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        crate::test_support::call(
            &mut w,
            c,
            CLEAR_AMBIENT_DIALOGS,
            &[Object(crate::scripting::value::OBJECT_INVALID)],
        );
        assert_eq!(
            w.bark_clears,
            [BarkClear {
                of: None,
                cancel_fade: true
            }]
        );
        assert!(w.bark_clears[0].takes(other, &[other]));
    }

    /// `ScriptCommand::CLEARAMBIENTDIALOGS` (0x006510F0) answers 1 (`StackPushInteger(1)` at 0x00651136) whatever it
    /// cleared.
    #[test]
    fn clear_ambient_dialogs_0x006510f0_answers_1() {
        use crate::scripting::value::Value::{Int, Object};
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(
            crate::test_support::call(&mut w, c, CLEAR_AMBIENT_DIALOGS, &[Object(c)]),
            [Int(1)]
        );
        assert_eq!(
            crate::test_support::call(
                &mut w,
                c,
                CLEAR_AMBIENT_DIALOGS,
                &[Object(crate::scripting::value::OBJECT_INVALID)]
            ),
            [Int(1)]
        );
    }

    fn live_entry(owner: u32, participants: &[u32]) -> crate::conversation::ambient::ActiveBark<'_> {
        crate::conversation::ambient::ActiveBark {
            owner,
            participants,
            started: 0.0,
        }
    }

    /// The ambient manager's map as it is made (`_Hash` 0x00749F20): one bucket.
    fn made() -> crate::conversation::ambient::BarkBuckets {
        crate::conversation::ambient::BarkBuckets::default()
    }

    /// `CAmbientDialogManager::Clear(id, all, flag)` (0x006FF8E0) with `all` (0x006FF992 `jnz` to the `EndEntry` call) ends
    /// every entry, whoever owns it and whoever takes part.
    #[test]
    fn ambient_dialog_clear_0x006ff8e0_all_ends_every_entry() {
        use crate::conversation::ambient::BarkClear;
        let all = BarkClear::script(crate::scripting::value::OBJECT_INVALID);
        let live = [live_entry(3, &[3]), live_entry(5, &[]), live_entry(9, &[9, 4])];
        assert_eq!(all.ended(&live, &made()), [0, 1, 2]);
    }

    /// `Clear` (0x006FF8E0) without `all` ends the entry keyed by the id (0x006FF99D `cmp eax, ebx`), even when its
    /// conversation does not list the id.
    #[test]
    fn ambient_dialog_clear_0x006ff8e0_ends_the_entry_keyed_by_the_id() {
        use crate::conversation::ambient::BarkClear;
        let live = [live_entry(7, &[]), live_entry(3, &[3])];
        assert_eq!(BarkClear::of(7, false).ended(&live, &made()), [0]);
    }

    /// `Clear` (0x006FF8E0) without `all` ends an entry keyed by another owner when its conversation has the id as a
    /// participant (`HasParticipant` 0x007F0930 at 0x006FF9AD, true at 0x006FF9B4).
    #[test]
    fn ambient_dialog_clear_0x006ff8e0_ends_entries_the_id_takes_part_in() {
        use crate::conversation::ambient::BarkClear;
        let live = [live_entry(3, &[3, 7]), live_entry(4, &[4, 8])];
        assert_eq!(BarkClear::of(7, false).ended(&live, &made()), [0]);
    }

    /// `Clear` (0x006FF8E0) without `all` leaves an entry neither keyed by the id nor having it as a participant (0x006FF9B4
    /// `jz 0x006ff9c3` passes the `EndEntry` call by).
    #[test]
    fn ambient_dialog_clear_0x006ff8e0_leaves_other_entries() {
        use crate::conversation::ambient::BarkClear;
        let live = [live_entry(3, &[3, 8]), live_entry(4, &[])];
        assert!(BarkClear::of(7, false).ended(&live, &made()).is_empty());
    }

    /// `Clear(id, all, flag)` (0x006FF8E0) hands its flag (pushed at 0x006FF9BA) to each `EndEntry` (0x006FF9BE) unchanged:
    /// the clear keeps it whichever entries it takes.
    #[test]
    fn ambient_dialog_clear_0x006ff8e0_passes_its_flag_to_end_entry() {
        use crate::conversation::ambient::BarkClear;
        assert!(BarkClear::of(7, true).cancel_fade);
        assert!(!BarkClear::of(7, false).cancel_fade);
        assert!(BarkClear::script(crate::scripting::value::OBJECT_INVALID).cancel_fade);
        assert!(BarkClear::script(7).cancel_fade);
    }

    /// `Clear` (0x006FF8E0) walks the list of the manager's map from its first node (0x006FF8FF) to its end (0x006FF985). The
    /// map as made has one bucket (`_Hash` 0x00749F20 at 0x00749F7B), and an insert over fewer than four entries takes no other
    /// (0x004D5FE8), so it ends the entries it takes in their keys' ascending order, whatever order they are held in, each once.
    #[test]
    fn ambient_dialog_clear_0x006ff8e0_ends_in_ascending_key_order_in_the_first_bucket() {
        use crate::conversation::ambient::BarkClear;
        let live = [
            live_entry(9, &[9, 7]),
            live_entry(2, &[2]),
            live_entry(7, &[]),
            live_entry(4, &[4, 7]),
        ];
        let mut buckets = made();
        for held in 0..4 {
            buckets.insert(held);
        }
        assert_eq!(buckets, made(), "four entries put in: still the one bucket");
        assert_eq!(BarkClear::of(7, false).ended(&live, &buckets), [3, 2, 0]);
        assert_eq!(
            BarkClear::script(crate::scripting::value::OBJECT_INVALID).ended(&live, &buckets),
            [1, 3, 2, 0]
        );
    }

    /// `Clear` (0x006FF8E0) walks the map's list, which holds its buckets in order and each bucket's keys ascending (the insert,
    /// 0x004D5FD0). The insert over four entries takes a second bucket (bucket count 1 at or under 4 >> 2, 0x004D5FDD), the mask
    /// still 1: the even keys are ended before the odd ones. The inserts over five to seven take none; the one over eight takes
    /// a third and the mask becomes 3 (0x004D604F): keys ending in binary 00, then 01 and 11 together (bucket 3 is not in use,
    /// so 3 less the mask's half and one), then 10. The buckets are kept when the entries are gone.
    #[test]
    fn ambient_dialog_clear_0x006ff8e0_ends_by_bucket_then_key_once_the_map_has_grown() {
        use crate::conversation::ambient::BarkClear;
        let all = BarkClear::script(crate::scripting::value::OBJECT_INVALID);
        let live = [
            live_entry(9, &[]),
            live_entry(2, &[]),
            live_entry(7, &[]),
            live_entry(4, &[]),
            live_entry(6, &[]),
        ];
        let mut buckets = made();
        for held in 0..5 {
            buckets.insert(held);
        }
        assert_ne!(buckets, made());
        assert_eq!(all.ended(&live, &buckets), [1, 3, 4, 2, 0], "2, 4, 6, then 7, 9");
        assert_eq!(BarkClear::of(7, false).ended(&live[..3], &buckets), [2]);
        let two = buckets;
        for held in 5..8 {
            buckets.insert(held);
        }
        assert_eq!(buckets, two, "no bucket taken under eight entries");
        buckets.insert(8);
        let live = [
            live_entry(6, &[]),
            live_entry(7, &[]),
            live_entry(8, &[]),
            live_entry(5, &[]),
            live_entry(4, &[]),
        ];
        assert_eq!(all.ended(&live, &buckets), [4, 2, 3, 1, 0], "4, 8, then 5, 7, then 6");
        let three = buckets;
        buckets.insert(0);
        assert_eq!(buckets, three, "an insert into the emptied map gives no bucket back");
    }

    /// `Clear` (0x006FF8E0) with no entries (+0x10 zero, 0x006FF8EE `jz 0x006ff9d1`) ends nothing.
    #[test]
    fn ambient_dialog_clear_0x006ff8e0_with_no_entries_ends_nothing() {
        use crate::conversation::ambient::BarkClear;
        assert!(
            BarkClear::script(crate::scripting::value::OBJECT_INVALID)
                .ended(&[], &made())
                .is_empty()
        );
        assert!(BarkClear::of(7, true).ended(&[], &made()).is_empty());
    }

    /// An object's destructor (`CCObject::~CCObject` 0x0069A140) and a party creature taken out of its area
    /// (`CCCreature::RemoveFromArea` 0x006B6E60) each end the creature's barks through `Clear(id, 0, 1)`.
    #[test]
    fn ccobject_destructor_0x0069a140_and_remove_from_area_0x006b6e60_end_the_barks() {
        use crate::conversation::ambient::BarkClear;
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.destroy(c);
        assert_eq!(w.bark_clears, [BarkClear::of(c, true)]);
        w.bark_clears.clear();
        let hero = w.hero();
        struct NoScripts;
        impl crate::scripting::events::Scripts for NoScripts {
            fn load(&mut self, _: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
                None
            }
        }
        crate::scripting::events::controlled_exits_area(&mut w, &mut NoScripts, None);
        assert!(w.bark_clears.contains(&BarkClear::of(hero, true)));
    }

    /// `CCObject::FindNearestByTag` 0x006973B0 at 0x00697564: the tag asked is filtered (`FUN_004c3bc0`: alphanumerics and
    /// underscores, at most 63) before it is compared with the objects' tags.
    #[test]
    fn find_nearest_by_tag_0x006973b0_filters_the_tag_asked() {
        use crate::conversation::tags::{filter_tag, find_nearest_by_tag};
        assert_eq!(filter_tag("gu-ard_1 !"), "guard_1");
        assert_eq!(filter_tag(&"a".repeat(70)).len(), 63);
        let (mut w, area) = crate::test_support::world();
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let found = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "guard_1",
            "guard",
            area,
            Vec3::new(3.0, 0.0, 0.0),
        );
        assert_eq!(find_nearest_by_tag(&w, me, "gu-ard_1 !", true), Some(found));
    }

    /// `CCObject::FindNearestByTag` 0x006973B0 walks the area's list (+0x690), where a later joiner comes before an equal x
    /// (`FindObjectIndexByX` 0x0067CD00 at `AddToObjectLists` 0x006824AB), and a later one at the same distance replaces
    /// the one found (0x00697613): of two of one tag at one place, the one that joined the area first is found.
    #[test]
    fn find_nearest_by_tag_0x006973b0_of_two_at_one_place_finds_the_first_joined() {
        use crate::conversation::tags::find_nearest_by_tag;
        /// Fixture: where both share their place.
        const PLACE: Vec3 = Vec3::new(3.0, 2.0, 0.0);
        let (mut w, area) = crate::test_support::world();
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let first = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "chest",
            "chest",
            area,
            PLACE,
        );
        let second = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "chest",
            "chest",
            area,
            PLACE,
        );
        assert_ne!(first, second);
        assert_eq!(find_nearest_by_tag(&w, me, "chest", true), Some(first));
    }

    /// `CCObject::FindNearestByTag` 0x006973B0: an empty tag finds nothing (0x0069745E, `return -1` at 0x0069748C), even with
    /// an object of an empty tag in the area; the test is on the tag as given, so a tag that filters to empty is not it.
    #[test]
    fn find_nearest_by_tag_0x006973b0_an_empty_tag_finds_nothing() {
        use crate::conversation::tags::find_nearest_by_tag;
        let (mut w, area) = crate::test_support::world();
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let blank = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "",
            "p",
            area,
            Vec3::new(1.0, 0.0, 0.0),
        );
        assert_eq!(find_nearest_by_tag(&w, me, "", true), None);
        assert_eq!(
            find_nearest_by_tag(&w, me, "-", true),
            Some(blank),
            "'-' is not empty as given; filtered it is, and matches the blank tag"
        );
    }

    /// `CCObject::FindNearestByTag` 0x006973B0: a reference with no area (`CCObject::Area` 0x00695180 answering 0, `JZ` at
    /// 0x0069742F) finds nothing, though objects share its area id and tag.
    #[test]
    fn find_nearest_by_tag_0x006973b0_a_reference_with_no_area_finds_nothing() {
        use crate::conversation::tags::find_nearest_by_tag;
        let (mut w, area) = crate::test_support::world();
        // An area id naming an object that is not an area.
        let not_an_area = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "x",
            "x",
            area,
            Vec3::ZERO,
        );
        let me = crate::test_support::creature(&mut w, not_an_area, 0, Vec3::ZERO);
        let _peer = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "box",
            "box",
            not_an_area,
            Vec3::new(1.0, 0.0, 0.0),
        );
        assert_eq!(find_nearest_by_tag(&w, me, "box", true), None);
        // An area id naming nothing.
        let gone = 0x00FF_FF00;
        assert!(w.get(gone).is_none());
        let lost = crate::test_support::creature(&mut w, gone, 0, Vec3::ZERO);
        let _peer = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "crate",
            "crate",
            gone,
            Vec3::new(1.0, 0.0, 0.0),
        );
        assert_eq!(find_nearest_by_tag(&w, lost, "crate", true), None);
    }

    /// `CCObject::FindNearestByTag` 0x006973B0: only a strictly farther match is skipped (`FCOMPP; TEST AH, 1; JNZ` at
    /// 0x00697613), so of two at one distance on either side the one later in the area's list (+0x690, by x: the greater
    /// x) is found, whichever joined first.
    #[test]
    fn find_nearest_by_tag_0x006973b0_of_two_at_one_distance_finds_the_later_in_the_list() {
        use crate::conversation::tags::find_nearest_by_tag;
        let (mut w, area) = crate::test_support::world();
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let right = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "urn",
            "urn",
            area,
            Vec3::new(3.0, 0.0, 0.0),
        );
        let _left = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "urn",
            "urn",
            area,
            Vec3::new(-3.0, 0.0, 0.0),
        );
        assert_eq!(find_nearest_by_tag(&w, me, "urn", true), Some(right));
        let _left = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "pot",
            "pot",
            area,
            Vec3::new(-3.0, 0.0, 0.0),
        );
        let right = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "pot",
            "pot",
            area,
            Vec3::new(3.0, 0.0, 0.0),
        );
        assert_eq!(find_nearest_by_tag(&w, me, "pot", true), Some(right));
    }

    /// `CCObject::FindNearestByTag` 0x006973B0: only objects whose area id (+0x254) is the reference's area are taken
    /// (0x00697556); a nearer one of the tag in another area is passed over, and alone it is not found.
    #[test]
    fn find_nearest_by_tag_0x006973b0_takes_only_the_references_area() {
        use crate::conversation::tags::find_nearest_by_tag;
        let (mut w, area) = crate::test_support::world();
        let other = w.add(
            crate::world::state::object::ObjectType::Area,
            "b",
            "b",
            w.module(),
            Vec3::ZERO,
        );
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let _there = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "door",
            "door",
            other,
            Vec3::new(1.0, 0.0, 0.0),
        );
        let here = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "door",
            "door",
            area,
            Vec3::new(8.0, 0.0, 0.0),
        );
        let _only_there = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "gate",
            "gate",
            other,
            Vec3::new(1.0, 0.0, 0.0),
        );
        assert_eq!(find_nearest_by_tag(&w, me, "door", true), Some(here));
        assert_eq!(find_nearest_by_tag(&w, me, "gate", true), None);
    }

    /// `CCObject::FindNearestByTag` 0x006973B0: the filtered tag is compared with the object's (+0xB8) exactly, case and
    /// all (`operator==` at 0x00697580).
    #[test]
    fn find_nearest_by_tag_0x006973b0_compares_the_tag_exactly() {
        use crate::conversation::tags::find_nearest_by_tag;
        let (mut w, area) = crate::test_support::world();
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let guard = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "guard",
            "g",
            area,
            Vec3::new(2.0, 0.0, 0.0),
        );
        assert_eq!(find_nearest_by_tag(&w, me, "GUARD", true), None);
        assert_eq!(find_nearest_by_tag(&w, me, "guar", true), None);
        assert_eq!(find_nearest_by_tag(&w, me, "guard", true), Some(guard));
    }

    /// `CCObject::FindNearestByTag` 0x006973B0: an inactive object (`IsActive`, slot 0x6C at 0x00697531) is passed over unless
    /// inactive ones are included (0x00697537).
    #[test]
    fn find_nearest_by_tag_0x006973b0_skips_the_inactive_unless_included() {
        use crate::conversation::tags::find_nearest_by_tag;
        let (mut w, area) = crate::test_support::world();
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let asleep = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "lamp",
            "l",
            area,
            Vec3::new(1.0, 0.0, 0.0),
        );
        w.get_mut(asleep).unwrap().active = false;
        let awake = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "lamp",
            "l",
            area,
            Vec3::new(5.0, 0.0, 0.0),
        );
        assert_eq!(find_nearest_by_tag(&w, me, "lamp", false), Some(awake));
        assert_eq!(find_nearest_by_tag(&w, me, "lamp", true), Some(asleep));
        w.get_mut(awake).unwrap().active = false;
        assert_eq!(find_nearest_by_tag(&w, me, "lamp", false), None);
    }

    /// `CCObject::FindNearestByTag` 0x006973B0: of the matches, the nearest in 3D (x, y and z of +0x120, 0x006975DE) is found,
    /// and the reference itself is not left out.
    #[test]
    fn find_nearest_by_tag_0x006973b0_finds_the_nearest_in_3d_the_reference_included() {
        use crate::conversation::tags::find_nearest_by_tag;
        let (mut w, area) = crate::test_support::world();
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        // Nearer in x and y alone, farther with its height.
        let _high = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "post",
            "p",
            area,
            Vec3::new(1.0, 0.0, 4.0),
        );
        let low = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "post",
            "p",
            area,
            Vec3::new(3.0, 0.0, 0.0),
        );
        let _far = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "post",
            "p",
            area,
            Vec3::new(-7.0, 2.0, 0.0),
        );
        assert_eq!(find_nearest_by_tag(&w, me, "post", true), Some(low));
        // The reference's own tag: it is at no distance from itself.
        let tagged = w.add(
            crate::world::state::object::ObjectType::Creature,
            "post",
            "c",
            area,
            Vec3::new(2.0, 2.0, 0.0),
        );
        assert_eq!(find_nearest_by_tag(&w, tagged, "post", true), Some(tagged));
    }

    /// `CCObject::FindNearestByTag` 0x006973B0: with no match the -1 it starts with (0x006973FF) is returned (0x00697692).
    #[test]
    fn find_nearest_by_tag_0x006973b0_with_no_match_finds_nothing() {
        use crate::conversation::tags::find_nearest_by_tag;
        let (mut w, area) = crate::test_support::world();
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let _other = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "barrel",
            "b",
            area,
            Vec3::new(1.0, 0.0, 0.0),
        );
        assert_eq!(find_nearest_by_tag(&w, me, "chest", true), None);
    }
}
