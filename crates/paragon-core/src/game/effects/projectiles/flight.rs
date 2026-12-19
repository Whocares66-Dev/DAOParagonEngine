//! Stepping and sweeping flights, raising impacts and reporting arrivals to the host.

use super::{DYNAMIC_MASK, Phase, Projectile, ProjectileArrival, arrival_on};
use crate::game::Game;
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::projectile::{RESULT_BLOCKED, Struck};
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use std::collections::HashSet;

/// What a projectile's update asks of its host, and tells it.
pub trait ProjectileHost {
    /// The level's ray from `from` to `to` under `mask` (the world's ray, 0x00648C60): where it met a shape and what it
    /// struck.
    fn ray(&mut self, from: Vec3, to: Vec3, mask: u32) -> Option<(Vec3, Struck)>;
    /// Shape owners in scene report order. One object may have multiple shapes. The sweep combines the rays
    /// and filters repeated owners in [`raycast_object_ids`].
    fn objects(&mut self, world: &World, from: Vec3, to: Vec3, mask: u32) -> Vec<u32>;
    /// It met a wall at `at` whose surface has a sound row, which plays there (0x007E67F0).
    fn met_wall(&mut self, projectile: &Projectile, at: Vec3, surface: i32);
    /// Its flight is over and its object goes (`Arrive` 0x007E90B0, the flight sound stopped at 0x007E9155), as it ends
    /// on `arrival`'s object, or with none: past 1000 m (0x007E9630) or with no arc to fly (0x007E6850), where it
    /// raised nothing.
    fn ended(&mut self, world: &World, id: u32, projectile: &Projectile, arrival: Option<Arrived>);
}

/// A level with no shapes and a host that sounds and draws nothing: what a host with no scene answers.
pub struct NoLevel;

impl ProjectileHost for NoLevel {
    fn ray(&mut self, _: Vec3, _: Vec3, _: u32) -> Option<(Vec3, Struck)> {
        None
    }

    fn objects(&mut self, _: &World, _: Vec3, _: Vec3, _: u32) -> Vec<u32> {
        Vec::new()
    }

    fn met_wall(&mut self, _: &Projectile, _: Vec3, _: i32) {}

    fn ended(&mut self, _: &World, _: u32, _: &Projectile, _: Option<Arrived>) {}
}

/// The manager's update over a level of `ray` and `objects` that sounds and draws nothing: what the tests run. Answers
/// the flights it ended, with how each ended.
#[cfg(test)]
pub(crate) fn fly_projectiles(
    world: &mut World,
    ray: &mut dyn FnMut(Vec3, Vec3, u32) -> Option<(Vec3, Struck)>,
    objects: &mut dyn FnMut(&World, Vec3, Vec3, u32) -> Vec<u32>,
) -> Vec<(u32, Option<Arrived>)> {
    struct Level<'a> {
        ray: &'a mut dyn FnMut(Vec3, Vec3, u32) -> Option<(Vec3, Struck)>,
        objects: &'a mut dyn FnMut(&World, Vec3, Vec3, u32) -> Vec<u32>,
        ended: Vec<(u32, Option<Arrived>)>,
    }
    impl ProjectileHost for Level<'_> {
        fn ray(&mut self, from: Vec3, to: Vec3, mask: u32) -> Option<(Vec3, Struck)> {
            (self.ray)(from, to, mask)
        }
        fn objects(&mut self, world: &World, from: Vec3, to: Vec3, mask: u32) -> Vec<u32> {
            (self.objects)(world, from, to, mask)
        }
        fn met_wall(&mut self, _: &Projectile, _: Vec3, _: i32) {}
        fn ended(&mut self, _: &World, id: u32, _: &Projectile, arrival: Option<Arrived>) {
            self.ended.push((id, arrival));
        }
    }
    let mut level = Level {
        ray,
        objects,
        ended: Vec::new(),
    };
    crate::game::combat::projectile_manager::update_projectiles(&mut crate::game::Game::bare(world), &mut level);
    level.ended
}

/// How a projectile's flight ended, for its sound and its drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrived {
    /// What it ended on (its +0x4C0: its target, or what stopped it; none for a wall or a miss's flight), with what it
    /// does there ([`arrival_on`]).
    pub on: Option<(u32, ProjectileArrival)>,
    /// Where it is.
    pub at: Vec3,
}

/// One projectile's update (`CProjectile::Update` 0x007E9630), run by the manager's
/// ([`crate::game::combat::projectile_manager::update_projectiles`]): one marked for removal goes; a held one waits for
/// its launch; one flown past 1000 m begins its cessation, with no impact.
///
/// In flight (`CProjectile::UpdateFlying` 0x007E9170), in order: the destination read again
/// (the target's hook node, else where the target stands, else the point: `GetDestination` 0x007E7120), the step toward
/// it, and the step swept (`SweepCollision` 0x007E8C10). The sweep's first part is the level's static ray, which a
/// wall, or an object that is neither its target (+0x4C0) nor its caster (+0x4BC), stops (0x007E8CF9..0x007E8D07): it
/// is left where it stopped, what stopped it becomes its target (0x007E949B), and its attack record's result becomes
/// BLOCKED unless it is a miss (0x007E94A6..0x007E94AB). The second part, for a row with DynamicCollisions and where
/// nothing stopped it, strikes the objects its step passed through, each once over its flight, with one impact naming
/// them, raised from where the step began (0x007E900D, before `SetPosition` 0x007E94BA); only an update that flew a
/// step sweeps (the launch's returns first, 0x007E918A). A flight that ends, on a stop or at its destination, arrives
/// ([`arrive`]); a launch that finds no arc ends with no impact (0x007E6850). A frame of no time moves nothing.
pub fn update_projectile(game: &mut Game<'_>, host: &mut dyn ProjectileHost, id: u32) {
    let Some(p) = game.world.projectile(id) else { return };
    match p.phase {
        Phase::Removed => {
            game.world.destroy(id);
            return;
        }
        Phase::Held => return,
        Phase::Flying if p.flying.flown_too_far() => {
            host.ended(game.world, id, p, None);
            game.world.destroy(id);
            return;
        }
        Phase::Flying => {}
    }
    let (owner, target, mut hook) = (p.owner, p.target, p.hook);
    let flight = p.flight;
    let now = game.world.clock().now;
    let aim = crate::game::cast::get_destination(game.world, target, &mut hook, p.point);
    let from = game.world.place(id).map_or(p.flying.at, |o| o.position);
    let dt = (now - p.last).max(0.0) as f32;
    // The distance flown before the static test runs, from the caster's space as it is now (`IsInsideCasterSpace`
    // 0x007E6A10): none for a projectile with no creature owner.
    let skip = crate::game::combat::projectile::arrow_sweep_skip(game.world, game.tables, owner);
    let step_began = p.flying;
    let mut flying = step_began;
    let (stop, arrived) = {
        let world = &mut *game.world;
        let mut roll = || world.random_mut().crt_rand();
        let mut ray = |a: Vec3, b: Vec3, m: u32| host.ray(a, b, m);
        match &flight {
            Some(flight) => flying.update(flight, dt, aim, skip, owner, target, &mut roll, &mut ray),
            None => flying.finish(aim, None, 0.0, owner, target, &mut roll, &mut ray),
        }
    };
    if arrived && stop.is_none() && flying.unreachable() {
        let Some(mut ended) = game.world.projectile(id).cloned() else {
            return;
        };
        ended.flying = flying;
        ended.hook = hook;
        host.ended(game.world, id, &ended, None);
        game.world.destroy(id);
        return;
    }
    let passed = match flight {
        Some(flight) if flight.dynamic_collisions && stop.is_none() && step_began.launched() && dt > 0.0 => {
            raycast_object_ids(host, game.world, from, flying.at, flight.width, id)
        }
        _ => Vec::new(),
    };
    if !arrived && stop.is_none() && passed.is_empty() {
        if let Some(place) = game.world.place_mut(id) {
            place.position = flying.at;
        }
        if let Some(p) = game.world.projectile_mut(id) {
            p.flying = flying;
            p.hook = hook;
            p.last = now;
        }
        return;
    }
    // The end callback sees both the old component in the world and the updated flight. A continuing impact can
    // move the component's payload out while it queues events, after the last host callback.
    let p = if arrived || stop.is_some() {
        game.world.projectile(id).cloned()
    } else {
        game.world.projectile_mut(id).map(std::mem::take)
    };
    let Some(mut p) = p else { return };
    p.flying = flying;
    p.hook = hook;
    if !passed.is_empty() {
        // Raised as the step began: its heading then (the model is turned after, 0x007E95E0), and where it was (the
        // object is moved after, `SetPosition` 0x007E94BA).
        p.flying = step_began;
        raise_impact(game, id, &mut p, Some(&passed));
        p.flying = flying;
        // The ids struck join the hit list after the impact (0x007E9012..0x007E9087).
        if p.hits.is_empty() && p.hits.capacity() < passed.len() {
            p.hits = passed;
        } else {
            p.hits.extend(passed);
        }
    }
    if let Some(stop) = stop {
        if let Some(surface) = stop.surface {
            host.met_wall(&p, stop.point, surface);
        }
        p.target = stop.object.unwrap_or(OBJECT_INVALID);
        if p.record.result != RESULT_MISS {
            p.record.result = RESULT_BLOCKED;
        }
    }
    p.last = now;
    if let Some(o) = game.world.place_mut(id) {
        o.position = p.flying.at;
    }
    if stop.is_some() || arrived {
        arrive(game, host, id, p);
    } else if let Some(stored) = game.world.projectile_mut(id) {
        *stored = p;
    }
}

/// `CProjectile::Arrive` (0x007E90B0), as a flight ends, in its order: the impact raised with no hit list
/// (`RaiseImpact` 0x007E89F0 at 0x007E90B7, [`raise_impact`]); its weapon trails off and its crust effect stopped, the
/// host's drawing; with the object it ended on (+0x4C0), the stick and the impact's sound ([`arrival_on`]); its flight
/// sound stopped and the stay begun (+0x448 3). The projectile object stays alive in [`Phase::Removed`] until the next
/// projectile update destroys it so queued impact handlers (such as `placeable_core.ncs` `Trap_HandleImpact`) can still
/// query `GetLocation(GetEventCreator(ev))` on the landed projectile.
pub fn arrive(game: &mut Game<'_>, host: &mut dyn ProjectileHost, id: u32, mut p: Projectile) {
    raise_impact(game, id, &mut p, None);
    let on = if game.tables.has_install() {
        arrival_on(game.tables, game.world, p.kind, p.target).map(|arrival| (p.target, arrival))
    } else {
        None
    };
    let at = p.flying.at;
    host.ended(game.world, id, &p, Some(Arrived { on, at }));
    p.phase = Phase::Removed;
    if let Some(stored) = game.world.projectile_mut(id) {
        *stored = p;
    }
}

/// `CProjectile::RaiseImpact` (0x007E89F0): to its event target, which is its owner where none was given (the store at
/// 0x007E8A02), and only where that object is (`GetObjectById`): a script's prepared event (SetProjectileImpactEvent's,
/// of a type not 0) is sent in place of the rest, its creator the projectile, and used up (0x007E8A72); else an
/// ability's projectile raises ABILITY_CAST_IMPACT from its cast record
/// ([`crate::game::combat::ability::queue_ability_cast_impact`], 0x007E71C0); else ATTACK_IMPACT from its attack record
/// (`raise_attack_impact`). `hits` is a sweep's list (none at the arrival). Each is queued due now with `receiver` as
/// both caller and target (`AIMaster::AddEventDeltaTime(0, 0, receiver, receiver, 10, event)`,
/// `CProjectile.cpp:458,882,889,912`).
fn raise_impact(game: &mut Game<'_>, id: u32, p: &mut Projectile, hits: Option<&[u32]>) {
    if p.event_target == OBJECT_INVALID {
        p.event_target = p.owner;
    }
    let receiver = p.event_target;
    if game.world.object(receiver).is_none() {
        return;
    }
    if p.impact.as_ref().is_some_and(|e| e.kind != 0)
        && let Some(mut event) = p.impact.take()
    {
        event.creator = id;
        game.world.add_event_now_by(receiver, receiver, event);
        return;
    }
    if let Some(record) = p.ability {
        crate::game::combat::ability::queue_ability_cast_impact(
            game.world,
            game.tables,
            id,
            receiver,
            &record,
            &p.flying,
            hits,
        );
        return;
    }
    raise_attack_impact(game, id, p, receiver, hits);
}

/// `CProjectile::RaiseAttackImpact` (0x007E87C0): `EVENT_TYPE_ATTACK_IMPACT` (29) to `receiver`, creator the
/// projectile; object 0 the event target, objects 1 and up the ids struck, or with no hit list (an arrival) the attack
/// record's target (0x007E88AA); ints 0 and 1 the record's result and damage effect (born 0 and -1, 0x00697254) and int
/// 2 the projectile's base item (+0x4B0, 0x007E8861); vector 0 where it is (+0x120) and vector 1 its model's Y axis,
/// the flight's direction (`GetModelRotation` 0x007E6D80, `GetYAxis` 0x004CBD30, `SetVector(1, ..)`), each a location's
/// position here, the one part of an event's location `GetEventLocation` (0x00658470) reads. Then, for a result other
/// than 0, 3 and 5, the on-hit events its load built ([`Projectile::on_hit`]), each queued to the same receiver, due
/// now, and the list emptied (0x007E8942..0x007E895B): a later impact of the same projectile (a sweep's, then the
/// arrival's) sends none.
fn raise_attack_impact(game: &mut Game<'_>, id: u32, p: &mut Projectile, receiver: u32, hits: Option<&[u32]>) {
    let at = game.world.place(id).map_or(p.flying.at, |o| o.position);
    let struck = hits.unwrap_or_else(|| std::slice::from_ref(&p.record.target));
    let e =
        crate::scripting::event_types::attack_impact::projectile(crate::scripting::event_types::attack_impact::Shot {
            projectile: id,
            receiver,
            struck,
            result: p.record.result,
            effect: p.record.effect,
            base_item: p.base_item,
            at,
            heading: p.flying.heading(),
        });
    game.world.add_event_now_by(receiver, receiver, e);
    if !matches!(p.record.result, 0 | RESULT_MISS | RESULT_BLOCKED) {
        for event in std::mem::take(&mut p.on_hit) {
            game.world.add_event_now_by(receiver, receiver, event);
        }
    }
}

/// The objects a step from `from` to `to` passes through that the hit list does not hold yet
/// (`CProjectile::SweepCollision` 0x007E8C10, part 2): `World::RaycastObjectIds` (0x00648FC0, called with the mask
/// pushed at 0x007E8D5A and the segment at 0x007E8D5F) under [`DYNAMIC_MASK`] along the step (0x007E8D71), and, for a
/// model wider than [`SIDE_RAYS_OVER`] (0x007E8D87), along two more, each shifted `width` to either side of the step
/// across its direction (`normalize(normalize(direction).cross(UnitZ))`, 0x007E8DA5 and 0x007E8DFB), the ids merged
/// without repeats (0x00648FC0 appends one only where `VectorIndexOf` does not find it). Then the ids in `p`'s hit list
/// (+0x498), its target (+0x4C0) and its caster (+0x4BC) are taken out (`VectorRemoveValue`, 0x007E8FB6..0x007E8FF4).
fn raycast_object_ids(
    host: &mut dyn ProjectileHost,
    world: &mut World,
    from: Vec3,
    to: Vec3,
    width: f32,
    projectile: u32,
) -> Vec<u32> {
    let mut rays = [host.objects(world, from, to, DYNAMIC_MASK), Vec::new(), Vec::new()];
    // The f32 width against the double (`FLD float` / `FCOMP double` at 0x007E8D76..0x007E8D7C; not above it, or a NaN,
    // casts no side rays: `TEST AH,0x41` / `JNZ` at 0x007E8D84).
    if width > SIDE_RAYS_OVER {
        // `Vector3::Normalized` (0x00451A30) of the step (0x007E8DA5), crossed with `UnitZ` (0x007E8DAA..0x007E8DF7)
        // and normalized again (0x007E8DFB): across the step, level; (1, 0, 0) where either is too short to have a
        // direction.
        let side = (to - from).normalized().cross(Vec3::Z).normalized() * width;
        for (hits, shift) in rays[1..].iter_mut().zip([side, -side]) {
            *hits = host.objects(world, from + shift, to + shift, DYNAMIC_MASK);
        }
    }
    let Some(p) = world.projectile(projectile) else {
        return Vec::new();
    };
    // Short rays are cheaper to compact in place. Crowded sweeps share one set across the rays and retain its
    // storage for the next sweep.
    if rays.iter().map(Vec::len).sum::<usize>() <= LINEAR_SWEEP_LIMIT {
        return merge_hits(rays, |id, found| {
            id != p.target && id != p.owner && !p.hits.contains(&id) && !found.contains(&id)
        });
    }
    let mut seen = std::mem::take(&mut world.ecs_mut().get_resource_or_init::<SweepScratch>().into_inner().0);
    if let Some(p) = world.projectile(projectile) {
        seen.extend(p.hits.iter().copied());
        seen.extend([p.target, p.owner]);
    }
    let found = merge_hits(rays, |id, _| seen.insert(id));
    seen.clear();
    world.ecs_mut().resource_mut::<SweepScratch>().0 = seen;
    found
}

#[derive(Default, bevy_ecs::resource::Resource)]
struct SweepScratch(HashSet<u32>);

const LINEAR_SWEEP_LIMIT: usize = 32;

fn merge_hits([mut found, left, right]: [Vec<u32>; 3], mut keep: impl FnMut(u32, &[u32]) -> bool) -> Vec<u32> {
    retain_hits(&mut found, &mut keep);
    for mut hits in [left, right] {
        if found.is_empty() && found.capacity() < hits.len() {
            retain_hits(&mut hits, &mut keep);
            found = hits;
        } else {
            for id in hits {
                if keep(id, &found) {
                    found.push(id);
                }
            }
        }
    }
    found
}

/// Compacts the host's buffer in scene order so it can carry the sweep's hits.
fn retain_hits(hits: &mut Vec<u32>, keep: &mut impl FnMut(u32, &[u32]) -> bool) {
    let mut kept = 0;
    for at in 0..hits.len() {
        let id = hits[at];
        if keep(id, &hits[..kept]) {
            hits[kept] = id;
            kept += 1;
        }
    }
    hits.truncate(kept);
}

/// A width equal to the widened float 0.1 at 0x00AE7D70 casts no side rays (0x007E8D7C).
const SIDE_RAYS_OVER: f32 = 0.1;

#[cfg(test)]
#[test]
fn crowded_sweeps_remember_hits_and_keep_the_order_of_the_rays() {
    use crate::game::combat::ability::Flight;

    let mut world = World::default();
    let id = super::add_projectile(
        &mut world,
        &crate::game::NO_TABLES,
        1,
        OBJECT_INVALID,
        Vec3::ZERO,
        |p| {
            p.phase = Phase::Flying;
            p.point = Vec3::new(20.0, 0.0, 0.0);
            p.owner = 98;
            p.target = 99;
            p.hits.push(100);
            p.flight = Some(Flight {
                initial: 10.0,
                acceleration: 0.0,
                min: 10.0,
                top: 10.0,
                simulation: false,
                mass: 0.0,
                static_collisions: false,
                dynamic_collisions: true,
                length: 0.0,
                width: 0.5,
            });
        },
    );
    fly_projectiles(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
    for last in [139, 140] {
        world.clock_mut().now += 0.1;
        // An owner can have several shapes on the same ray as well as on adjacent rays.
        let center = (98..135).rev().chain([101, 101, 131]).collect();
        let mut rays = [center, vec![123, 135, 136], vec![135, 137, 138, last]].into_iter();
        fly_projectiles(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| rays.next().unwrap());
    }
    let expected: Vec<_> = std::iter::once(100).chain((101..135).rev()).chain(135..=140).collect();
    assert_eq!(world.projectile(id).unwrap().hits, expected);
}

/// `CProjectile::RaiseImpact` (0x007E89F0, `CProjectile.cpp:912`) and `CProjectile::RaiseAttackImpact` (0x007E87C0,
/// `CProjectile.cpp:882,889`) pass `receiver` as both queue caller and target to `AIMaster::AddEventDeltaTime`,
/// keeping the projectile (or on-hit item) as each event's `creator`.
#[cfg(test)]
#[test]
fn projectile_impacts_and_on_hit_queue_receiver_as_caller() {
    use crate::scripting::events::EventData;
    use crate::world::state::object::ObjectType;

    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let receiver = world.add(ObjectType::Creature, "r", "r", area, Vec3::ZERO);
    let weapon = world.add(ObjectType::Item, "w", "w", OBJECT_INVALID, Vec3::ZERO);

    // Prepared script impact event (`CProjectile.cpp:912`).
    let custom_proj = super::add_projectile(&mut world, &crate::game::NO_TABLES, 1, area, Vec3::ZERO, |p| {
        p.event_target = receiver;
        p.impact = Some(EventData::new(1066));
    });
    let p = world.projectile(custom_proj).cloned().unwrap();
    arrive(&mut Game::bare(&mut world), &mut NoLevel, custom_proj, p);
    {
        let written = world.write_event_queue();
        let [one] = &written[..] else {
            panic!("expected 1 queued impact, got {}", written.len());
        };
        assert_eq!((one.caller, one.target), (receiver, receiver));
        assert_eq!(one.data.unwrap().event.creator, custom_proj);
    }
    world.truncate_queue(0);

    // Attack impact + on-hit event (`CProjectile.cpp:882,889`).
    let mut on_hit = EventData::new(crate::scripting::event_types::item_onhit::KIND);
    on_hit.creator = weapon;
    let shot_proj = super::add_projectile(&mut world, &crate::game::NO_TABLES, 1, area, Vec3::ZERO, |p| {
        p.event_target = receiver;
        p.record.result = 1;
        p.on_hit = vec![on_hit];
    });
    let p = world.projectile(shot_proj).cloned().unwrap();
    arrive(&mut Game::bare(&mut world), &mut NoLevel, shot_proj, p);
    let written = world.write_event_queue();
    assert_eq!(written.len(), 2);
    assert_eq!((written[0].caller, written[0].target), (receiver, receiver));
    assert_eq!(written[0].data.unwrap().event.creator, shot_proj);
    assert_eq!((written[1].caller, written[1].target), (receiver, receiver));
    assert_eq!(written[1].data.unwrap().event.creator, weapon);
}
