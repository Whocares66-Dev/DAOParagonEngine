use crate::game::combat::CreatureData;
use crate::math::Vec3;
use crate::scripting::events::EventData;
use crate::world::World;
use crate::world::state::object::place::Place;

/// script.ldf's `EVENT_TYPE_HEARTBEAT2` and `EVENT_TYPE_ROAM_DIST_EXCEEDED`.
pub const HEARTBEAT2: i32 = crate::scripting::event_types::heartbeat2::KIND;
pub const ROAM_DIST_EXCEEDED: i32 = crate::scripting::event_types::roam_dist_exceeded::KIND;

/// `CheckRoamDistance` (0x006A2D30) looks once its timer (+0xCE8) is past this many milliseconds.
pub(super) const ROAM_CHECK_MS: f32 = 2000.0;

/// Queues an event to the creature through `AIMaster::AddEventDeltaTime` (0x0064ACE0) with no delay, the creature the
/// entry's caller and its addressee.
pub(crate) fn raise(world: &mut World, creature: u32, event: EventData) {
    world.add_event_now_by(creature, creature, event);
}

/// `CheckRoamDistance` (0x006A2D30, in the statue block after the threat table and the approach timer) for one creature
/// at its turn: with a radius (+0xCE0) other than 0, its timer counts the update's milliseconds; once past 2,000 ms the
/// 3-D distance from the roam centre (+0xCD0) to the creature is compared with the radius, within it the flag clears,
/// beyond it and with the flag clear ROAM_DIST_EXCEEDED (97) is queued and the flag set, and the timer is zeroed before
/// it counts the update. `ms` is the frame's, which a world with no pass gives. Run where the turn's statue block runs.
pub(crate) fn check_roam_distance(world: &mut World, id: u32, ms: f32) {
    let Some(entity) = world.entity_of(id) else { return };
    let Ok(entity_ref) = world.ecs().get_entity(entity) else {
        return;
    };
    let Some(radius) = entity_ref
        .get::<CreatureData>()
        .map(|c| c.roam_radius)
        .filter(|&r| r != 0.0)
    else {
        return;
    };
    let Some(at) = entity_ref.get::<Place>().map(|p| p.position) else {
        return;
    };
    // The creature's own update time (`ObjectTimer` +8): all the frames since its last update.
    let ms = world.update_ms(id, ms);
    let Some(mut c) = world.ecs_mut().get_mut::<CreatureData>(entity) else {
        return;
    };
    let mut out = false;
    if c.timers.roam_ms > ROAM_CHECK_MS {
        let centre = c.roam.as_ref().map_or(Vec3::ZERO, |l| l.position);
        let d = centre.distance(at);
        // Only a radius below the distance is beyond it (0x006A2DAE `FCOMPP` / `TEST AH,0x5` / `JP`): an unordered
        // compare (a NaN radius or distance) clears the flag as within does.
        if radius.partial_cmp(&d) != Some(std::cmp::Ordering::Less) {
            c.timers.roam_out = false;
        } else if !c.timers.roam_out {
            out = true;
            c.timers.roam_out = true;
        }
        c.timers.roam_ms = 0.0;
    }
    c.timers.roam_ms += ms;
    if out {
        raise(
            world,
            id,
            crate::scripting::event_types::roam_dist_exceeded::left_radius(),
        );
    }
}

/// The heartbeat of one creature's update (outside both blocks, 0x006BE889): with an interval (+0xC98) above 0, the
/// update's seconds are added to +0xC9C and, once strictly past the interval, HEARTBEAT2 (81) is queued with that sum
/// as its float 0 and the sum reset to 0. Run for every creature whose update runs (`crate::world_update::turn_of`).
pub(crate) fn heartbeat(world: &mut World, id: u32, ms: f32) {
    let Some(entity) = world.entity_of(id) else { return };
    let Some(interval) = world
        .ecs()
        .get::<CreatureData>(entity)
        .and_then(|o| o.heartbeat.filter(|i| *i > 0.0))
    else {
        return;
    };
    let ms = world.update_ms(id, ms);
    let Some(mut o) = world.ecs_mut().get_mut::<CreatureData>(entity) else {
        return;
    };
    let t = &mut o.timers;
    // 0x006BE89C-0x006BE8AE: the update's seconds (`secs_of_ms`, 0x006BE5B8) added to +0xC9C, as floats.
    t.heartbeat_s += crate::ai::ai_slice::secs_of_ms(ms);
    if t.heartbeat_s > interval {
        let sum = t.heartbeat_s;
        t.heartbeat_s = 0.0;
        // 0x006BE901..0x006BE918 sets the creator and float 0. Delivery supplies the target.
        let mut beat = EventData::new(HEARTBEAT2);
        beat.creator = id;
        beat.data.set(crate::scripting::event_types::heartbeat2::SECONDS, sum);
        raise(world, id, beat);
    }
}
