//! The creature's requirements: the world update, its parts and the blocks a creature's kind skips
//! (`CCCreature::Update`).

use super::*;
use crate::game::creature_update::HEARTBEAT2;

/// A creature as a row makes it: of combatant type `combatant` (+0xBD4), a statue or not (+0xC94).
struct Row {
    case: &'static str,
    combatant: i32,
    statue: i32,
    perceives: bool,
    regenerates: bool,
}

#[rustfmt::skip]
const ROWS: [Row; 3] = [
    Row { case: "a combatant", combatant: 0, statue: 0, perceives: true, regenerates: true },
    Row { case: "a statue", combatant: 0, statue: 1, perceives: true, regenerates: false },
    Row { case: "a non-combatant", combatant: 1, statue: 0, perceives: false, regenerates: false },
];

/// A perception range the friend 5 m away is within.
const FRIEND_IN_RANGE: f32 = 10.0;

/// Two whole frames over a creature of `row`'s kind, its health regenerating 3 a step and a heartbeat due, beside a
/// friend 5 m away: who the frames stepped, and the creature and the friend.
fn two_frames(row: &Row) -> (World, u32, u32, Vec<u32>) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let friend = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
    // A range past the friend, as a template's load gives one (the constructor's is 0.0).
    perception_range(&mut w, c, FRIEND_IN_RANGE);
    set(&mut w, c, HEALTH_REGEN, BASE, 3.0);
    template_field(&mut w, c, "creature.profile.combatant", row.combatant);
    template_field(&mut w, c, "creature.statue.is_statue", row.statue);
    w.creature_data_mut(c).heartbeat = Some(1.0);
    let stepped = frames(&mut w, &Sight::default(), &[16.0, 3001.0]);
    (w, c, friend, stepped)
}

/// Whenever an active creature's world update runs, the world update shall run its perception only for combatant type 0
/// and its regeneration only for combatant type 0 that is no statue. [CCCreature::Update 0x006BE4B0: 0x006BE77F,
/// 0x006BE786, 0x006BE7A9]
#[test]
fn the_world_update_skips_the_blocks_a_creatures_kind_has_not() {
    for row in &ROWS {
        let (mut w, c, friend, _) = two_frames(row);
        assert_eq!(perceives(&mut w, c, friend), row.perceives, "{}", row.case);
        assert_eq!(get(&mut w, c, HEALTH, CURRENT) > 50.0, row.regenerates, "{}", row.case);
    }
}

/// Whenever an active creature's world update runs, the world update shall immediately beat its heartbeat when due and
/// step its commands at every update, whatever its combatant type and statue byte. [CCCreature::Update 0x006BE4B0:
/// 0x006BE889, 0x006BE904, 0x006BE958; StepCommands 0x0073D320]
#[test]
fn the_world_update_beats_and_steps_every_creature() {
    for row in &ROWS {
        let (mut w, c, _, stepped) = two_frames(row);
        assert!(
            told(&mut w, c).iter().any(|e| e.0 == HEARTBEAT2),
            "{}: it beats",
            row.case
        );
        assert_eq!(
            stepped.iter().filter(|&&id| id == c).count(),
            2,
            "{}: a step each frame",
            row.case
        );
    }
}

/// When a creature's heartbeat is due, the world update shall queue HEARTBEAT2 to it naming it the creator and leaving
/// the target field to the delivery, float 0 the seconds summed. [CCCreature::Update 0x006BE4B0: 0x006BE901 the
/// creator, 0x006BE904 the type, SetFloat(0) at 0x006BE918, no +0x28 written; AddEventDeltaTime 0x0064ACE0 at
/// 0x006BE93F]
#[test]
fn the_heartbeat_names_the_creature_its_creator_and_no_target() {
    let (mut w, c, _, _) = two_frames(&ROWS[0]);
    let beats: Vec<_> = std::iter::from_fn(|| w.next_given_to())
        .filter(|(to, q)| *to == c && q.event.kind == HEARTBEAT2)
        .map(|(_, q)| (q.event.creator, q.event.target, q.event.data.floats().len()))
        .collect();
    assert_eq!(beats, [(c, OBJECT_INVALID, 1)]);
}
