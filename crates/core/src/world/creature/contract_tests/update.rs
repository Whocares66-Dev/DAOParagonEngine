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

/// Two whole frames over a creature of `row`'s kind, its health regenerating 3 a step and a heartbeat due, beside a
/// friend 5 m away: who the frames stepped, and the creature and the friend.
fn two_frames(row: &Row) -> (World, u32, u32, Vec<u32>) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let friend = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
    set(&mut w, c, HEALTH_REGEN, BASE, 3.0);
    template_field(&mut w, c, "combatant", row.combatant);
    template_field(&mut w, c, "statue", row.statue);
    w.get_mut(c).unwrap().creature.heartbeat = Some(1.0);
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
