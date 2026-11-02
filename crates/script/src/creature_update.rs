//! A creature's update as `CCCreature::Update` (0x006BE4B0) gates it: one place for the tests every per-creature pass
//! (perception, threat, regeneration, the heartbeat and roam checks) shares, and the two engine events that function
//! raises itself, EVENT_TYPE_HEARTBEAT2 and EVENT_TYPE_ROAM_DIST_EXCEEDED.
//!
//! The function's shape, read in the exe: nothing at all unless the creature is active (+0x2C5) and, in the dialogue
//! mode, not a participant of the conversation. `World_Update` (0x0064B010) runs it only for the objects of the AI
//! level lists, so a creature at level -1 is not updated ([`crate::party::updated`]). Then, in order: the idle-twitch
//! and ambient timers; the effects' ageing; corpse decay; **if `Combatant` (+0xBD4) is 0**: `UpdatePerception`, and
//! **if the statue byte (+0xC94) is 0**: the threat table, the approach timer, `CheckRoamDistance`, regeneration, the
//! melee rings and the party's update; then, outside both, the heartbeat; then the commands' step.

use crate::commands::Location;
use crate::vm::events::{EventData, Queued};
use crate::world::{ObjectType, World};

/// script.ldf's `EVENT_TYPE_HEARTBEAT2` and `EVENT_TYPE_ROAM_DIST_EXCEEDED`.
pub const HEARTBEAT2: i32 = 81;
pub const ROAM_DIST_EXCEEDED: i32 = 97;

/// `CheckRoamDistance` (0x006A2D30) looks once its timer (+0xCE8) is past this many milliseconds.
const ROAM_CHECK_MS: f32 = 2000.0;

/// The creature's per-creature timers this module keeps (not saved: the exe's are the constructor's after a load).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UpdateTimers {
    /// The heartbeat's accumulator in seconds (+0xC9C); the interval is `CreatureData::heartbeat` (+0xC98).
    pub heartbeat_s: f32,
    /// The roam check's accumulator in milliseconds (+0xCE8) and whether the creature is beyond its radius and has been
    /// told so (+0xCE4).
    pub roam_ms: f32,
    pub roam_out: bool,
}

/// Whether `CCCreature::Update` runs for the creature at all: a creature in an AI level list (level 0 to 4), active,
/// and not held by a conversation or a cut (`World::update_held`).
pub(crate) fn updates(world: &World, id: u32) -> bool {
    world
        .get(id)
        .is_some_and(|o| o.kind == ObjectType::Creature && o.active)
        && crate::party::updated(world, id)
        && !world.update_held(id)
}

/// Whether the update gets into the `Combatant` (+0xBD4) = 0 block, where perception is.
pub(crate) fn updates_combatant(world: &World, id: u32) -> bool {
    updates(world, id) && state(world, id, "combatant") == 0
}

/// Whether it gets into the statue (+0xC94) = 0 block inside that one: the threat table, the roam check, regeneration.
pub(crate) fn updates_free(world: &World, id: u32) -> bool {
    updates_combatant(world, id) && state(world, id, "statue") == 0
}

fn state(world: &World, id: u32, key: &str) -> i32 {
    world.get(id).and_then(|o| o.state.get(key).copied()).unwrap_or(0)
}

/// Queues an event through `AIMaster::AddEventDeltaTime` (0x0064ACE0) with no delay, the creature its creator and target.
fn raise(world: &mut World, creature: u32, kind: i32, floats: Vec<f32>) {
    let mut event = EventData::new(kind);
    event.creator = creature;
    event.target = creature;
    event.floats = floats;
    let at = world.now;
    world.queue_delayed(Queued {
        at,
        event,
        script: None,
    });
}

/// The checks of the update that raise events, for the frame of `ms` milliseconds.
///
/// `CheckRoamDistance` (0x006A2D30, in the statue block): with a radius (+0xCE0) other than 0, its timer counts the
/// frame; once past 2,000 ms the 3-D distance from the roam centre (+0xCD0) to the creature is compared with the radius,
/// within it the flag clears, beyond it and with the flag clear ROAM_DIST_EXCEEDED (97) is queued and the flag set, and
/// the timer is zeroed before it counts the frame. The heartbeat (outside both blocks, 0x006BE889): with an interval
/// (+0xC98) above 0, the frame's seconds are added to +0xC9C and, once strictly past the interval, HEARTBEAT2 (81) is
/// queued with that sum as its float 0 and the sum reset to 0.
pub fn raise_update_events(world: &mut World, ms: f32) {
    for id in world.ids() {
        if !updates(world, id) {
            continue;
        }
        let free = updates_free(world, id);
        let Some(o) = world.get_mut(id) else { continue };
        let (radius, centre, at) = (
            o.roam_radius,
            o.roam.as_ref().map_or([0.0; 3], |l: &Location| l.position),
            o.position,
        );
        let t = &mut o.creature.timers;
        let mut events = Vec::new();
        if free && radius != 0.0 {
            if t.roam_ms > ROAM_CHECK_MS {
                let d = (0..3).map(|i| (centre[i] - at[i]).powi(2)).sum::<f32>().sqrt();
                if d <= radius {
                    t.roam_out = false;
                } else if !t.roam_out {
                    events.push((ROAM_DIST_EXCEEDED, Vec::new()));
                    t.roam_out = true;
                }
                t.roam_ms = 0.0;
            }
            t.roam_ms += ms;
        }
        if let Some(interval) = o.creature.heartbeat.filter(|i| *i > 0.0) {
            let t = &mut o.creature.timers;
            t.heartbeat_s += ms * 0.001;
            if t.heartbeat_s > interval {
                events.push((HEARTBEAT2, vec![t.heartbeat_s]));
                t.heartbeat_s = 0.0;
            }
        }
        for (kind, floats) in events {
            raise(world, id, kind, floats);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drained(w: &mut World) -> Vec<i32> {
        w.take_due_events_for_test().iter().map(|e| e.kind).collect()
    }

    /// A creature and the hero in one area, so the creature is at an AI level and updates.
    fn setup() -> (World, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", area, [0.0; 3]);
        (w, c)
    }

    #[test]
    fn the_heartbeat_fires_strictly_past_its_interval() {
        let (mut w, c) = setup();
        w.get_mut(c).unwrap().creature.heartbeat = Some(1.0);
        raise_update_events(&mut w, 500.0);
        raise_update_events(&mut w, 500.0);
        assert!(drained(&mut w).is_empty(), "a sum equal to the interval is not past it");
        raise_update_events(&mut w, 1.0);
        assert_eq!(drained(&mut w), [HEARTBEAT2]);
        assert_eq!(w.get(c).unwrap().creature.timers.heartbeat_s, 0.0);
        w.get_mut(c).unwrap().creature.heartbeat = Some(0.0);
        raise_update_events(&mut w, 5000.0);
        assert!(drained(&mut w).is_empty());
    }

    #[test]
    fn roaming_beyond_the_radius_is_told_once() {
        let (mut w, c) = setup();
        {
            let o = w.get_mut(c).unwrap();
            o.roam_radius = 5.0;
            o.position = [10.0, 0.0, 0.0];
        }
        // The timer passes 2,000 ms on the third frame; the check runs on the fourth.
        for _ in 0..3 {
            raise_update_events(&mut w, 1000.0);
        }
        assert!(drained(&mut w).is_empty());
        raise_update_events(&mut w, 1000.0);
        assert_eq!(drained(&mut w), [ROAM_DIST_EXCEEDED]);
        for _ in 0..8 {
            raise_update_events(&mut w, 1000.0);
        }
        assert!(drained(&mut w).is_empty(), "once until back inside");
        w.get_mut(c).unwrap().position = [1.0, 0.0, 0.0];
        for _ in 0..4 {
            raise_update_events(&mut w, 1000.0);
        }
        w.get_mut(c).unwrap().position = [10.0, 0.0, 0.0];
        for _ in 0..4 {
            raise_update_events(&mut w, 1000.0);
        }
        assert_eq!(drained(&mut w), [ROAM_DIST_EXCEEDED]);
    }

    #[test]
    fn a_statue_a_non_combatant_or_a_creature_in_no_level_list_runs_nothing() {
        let (mut w, c) = setup();
        let far = w.add(ObjectType::Creature, "f", "", 99_999, [0.0; 3]);
        assert!(updates_free(&w, c) && !updates(&w, far));
        w.get_mut(c).unwrap().state.insert("statue", 1);
        assert!(updates_combatant(&w, c) && !updates_free(&w, c));
        w.get_mut(c).unwrap().state.insert("combatant", 1);
        assert!(updates(&w, c) && !updates_combatant(&w, c));
    }
}
