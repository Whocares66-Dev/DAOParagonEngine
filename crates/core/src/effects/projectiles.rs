//! Projectiles: fired by the scripts, flown and landed on their event's target.

use crate::combat::ability::Flight;
use crate::combat::attack::{Flying, Struck};
use crate::vm::events::EventData;
use crate::vm::functions::Functions;
use crate::vm::value::OBJECT_INVALID;
use crate::world::{ObjectType, World};

impl Functions<'_> {
    /// A projectile a script fires (FireProjectile, FireHomingProjectile: the shared handler
    /// 0x00661C70, DAOLib dev/script_commands/objects.md): none for nType 0 (OBJECT_INVALID);
    /// else a `CProjectile` with the fields the handler writes, its owner none (-1, never set),
    /// pushed by its id. Its flight is prj_base's row nType, the one flight of every projectile
    /// ([`Flying`], flown by [`fly_projectiles`] with the host's ray): it lands when it has flown from its source to the
    /// target point, or to the homing target where it stands now (the exe re-reads the destination each update,
    /// 0x007E7120), or is stopped by the level; a ballistic row flies its solved arc (`launch_angle`, `wide_angle` the high one) and is
    /// clamped onto the target point, or removed at the launch when it cannot reach it (DAOLib dev/EFFECTS.md, "Flight integration"). With no tables at hand it lands at once. It is put in no area (objects.md, "A projectile is put in no area", read 2026-10-29 by lib-agent-2): the
    /// handler discards the area it looks up and the projectile manager's add (0x00679EA0) takes none; its flight's wall
    /// sweep (0x007E8C10) meets the current area's scene, the host's to draw and sweep.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn fire_projectile(
        &mut self,
        kind: i32,
        source: [f32; 3],
        point: [f32; 3],
        target: u32,
        crust: i32,
        wide_angle: bool,
        event_target: u32,
    ) -> u32 {
        if kind == 0 {
            return OBJECT_INVALID;
        }
        let flight = self.data.and_then(|d| Flight::read(d, kind));
        let last = self.world.now;
        let id = self.world.add(ObjectType::Projectile, "", "", OBJECT_INVALID, source);
        if let Some(o) = self.world.get_mut(id) {
            o.projectile = Some(Projectile {
                kind,
                point,
                target,
                crust,
                hook: 0,
                wide_angle,
                event_target,
                impact: None,
                flight,
                flying: Flying::new(source).with_wide_angle(wide_angle),
                hits: Vec::new(),
                last,
                landed: false,
            });
        }
        id
    }
}

/// A projectile a script fired, as the `CProjectile` (0x007E8410) keeps what the script handler
/// writes (DAOLib dev/script_commands/objects.md): its prj_base row (+0x4A4), the target point
/// (+0x4E0) and object (+0x4C0, none for FireProjectile), the crust effect (+0x4AC, the effect the start 0x007E7062
/// makes and keeps at +0x480), the wide angle (+0x4B9), the event target (+0x4C4), the custom impact event (+0x4F4,
/// SetProjectileImpactEvent's), its flight and where it is, and whether it has landed. Its source position (+0x4D0) is the object's position. The
/// caster's crust hook (+0x4B4, read only by the hold-node function 0x007E6DA0) keeps the constructor's 2 and is not
/// kept here: a script projectile has no caster (owner +0x4BC -1), so no hold node, and its model sits at its source
/// (objects.md, "The crust is two fields", read 2026-10-29 by lib-agent-2).
#[derive(Clone, Debug, PartialEq)]
pub struct Projectile {
    pub kind: i32,
    pub point: [f32; 3],
    pub target: u32,
    pub crust: i32,
    /// The crust hook it sticks to (+0x4A8): 0 as the constructor leaves it (0x007E8522, EBX zeroed at 0x007E847C), written when its
    /// load ends with a target (`projectile_manager::start_hook`, 0x00679B10); the look-at tries it first (0x006CAD18).
    pub hook: u32,
    pub wide_angle: bool,
    pub event_target: u32,
    pub impact: Option<EventData>,
    /// The row's flight, none where no tables were at hand (the projectile then lands on its first update).
    pub flight: Option<Flight>,
    pub flying: Flying,
    /// The objects it has struck on its way (the hit list, +0x498): each is struck once.
    pub hits: Vec<u32>,
    /// The game time of its last update.
    pub last: f64,
    pub landed: bool,
}

/// Every projectile a script fired flown to the game time now (`CProjectile::UpdateFlying`, 0x007E9170): its destination
/// re-read, its step swept by the host's `ray(from, to, mask)` (the level's, 0x007E8C10; a script projectile has no caster,
/// so no space of one to skip: `CProjectile::New` 0x00679670 takes none, the constructor stores -1 at +0x4BC, 0x007E8574, and
/// `FireProjectile` 0x00661C70 writes none), and its flight ended on a stop or an arrival, the projectile left where it is to
/// land ([`land_projectiles`]). One flown past 1000 m is removed with no impact (0x007E9630). The host runs this each frame
/// before the world's events are taken; a frame of no time moves nothing.
pub fn fly_projectiles(
    world: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    ray: &mut dyn FnMut([f32; 3], [f32; 3], u32) -> Option<([f32; 3], Struck)>,
) {
    let now = world.now;
    for id in world.ids() {
        let Some(p) = world.get(id).and_then(|o| o.projectile.clone()) else {
            continue;
        };
        if p.landed {
            continue;
        }
        let aim = world.get(p.target).map_or(p.point, |t| t.position);
        let from = world.get(id).map_or(p.flying.at, |o| o.position);
        let mut flying = p.flying;
        let dt = (now - p.last).max(0.0) as f32;
        let (stop, arrived) = match &p.flight {
            Some(flight) => flying.update(
                flight,
                dt,
                aim,
                0.0,
                OBJECT_INVALID,
                p.target,
                &mut || world.random_below(100) as u32,
                &mut *ray,
            ),
            None => flying.finish(
                aim,
                None,
                0.0,
                OBJECT_INVALID,
                p.target,
                &mut || world.random_below(100) as u32,
                &mut *ray,
            ),
        };
        let lost = arrived && stop.is_none() && flying.lost();
        if lost {
            world.destroy(id);
            continue;
        }
        // The second part of the sweep (0x007E8C10), for a row with DynamicCollisions and where no static shape stopped it:
        // the creatures its step passes through, each struck once, which the impact event names.
        let passed = match (&p.flight, stop.is_none()) {
            (Some(flight), true) if flight.dynamic_collisions => {
                creatures_crossed(world, data, from, flying.at, &p.hits, p.target)
            }
            _ => Vec::new(),
        };
        if let Some(o) = world.get_mut(id) {
            o.position = flying.at;
            if let Some(p) = o.projectile.as_mut() {
                p.flying = flying;
                p.last = now;
                p.landed = stop.is_some() || arrived;
                p.hits.extend(&passed);
            }
        }
        if !passed.is_empty() {
            raise_impact(world, id, &passed);
        }
    }
}

/// The creatures (alive, in the area shown) a step from `from` to `to` passes through, but those in `skip` (the hit list; a
/// script projectile has no caster and its item is none) and its target (+0x4C0): `World::RaycastObjectIds` under mask 0x20002 (0x007E8C10 part 2, the scene raycast `World::RaycastObjectIds` called at 0x007E8D5F). INFERRED (#169): the
/// ray meets a creature's physics shape, which the script world does not keep; here it is a vertical cylinder of the
/// creature's personal space and [`CREATURE_HEIGHT`], and the sideways rays of a width +0x470 (0 on a script projectile) do
/// not exist.
fn creatures_crossed(
    world: &World,
    data: Option<&dyn crate::world::game::Data>,
    from: [f32; 3],
    to: [f32; 3],
    skip: &[u32],
    target: u32,
) -> Vec<u32> {
    // The area shown: the script projectile has none of its own (objects.md), so the hero's.
    let area = world.get(world.hero()).map_or(OBJECT_INVALID, |h| h.area);
    let mut found: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|id| !skip.contains(id))
        // The ids removed before the impact are the hit list, then the object at +0x4C0 (the target) and the caster at +0x4BC
        // (VectorRemoveValue, 0x007E8FE4 and 0x007E8FF4); a script projectile has no caster (-1), which no creature is.
        .filter(|&id| id != target)
        .filter(|&id| {
            let Some(c) = world
                .get(id)
                .filter(|c| c.kind == ObjectType::Creature && c.area == area)
            else {
                return false;
            };
            let radius = crate::combat::attack::per_space_of(data, c.appearance);
            !world.creature_dead(id) && segment_meets_cylinder(from, to, c.position, radius, CREATURE_HEIGHT)
        })
        .collect();
    found.sort_unstable();
    found
}

/// A creature's height for the sweep above, metres.
const CREATURE_HEIGHT: f32 = 2.0;

/// Whether the segment meets the upright cylinder of `radius` and `height` standing on `base`.
fn segment_meets_cylinder(from: [f32; 3], to: [f32; 3], base: [f32; 3], radius: f32, height: f32) -> bool {
    // Sampled finely along the segment: a bolt's step is metres long and a creature's cylinder tens of centimetres across.
    let length = (0..3).map(|i| (to[i] - from[i]).powi(2)).sum::<f32>().sqrt();
    let n = ((length / (radius * 0.5).max(0.05)).ceil() as usize).max(1);
    (0..=n).any(|k| {
        let t = k as f32 / n as f32;
        let at: [f32; 3] = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t);
        (at[0] - base[0]).hypot(at[1] - base[1]) <= radius && (base[2]..=base[2] + height).contains(&at[2])
    })
}

/// `CProjectile::RaiseImpact` with a hit list (0x007E87C0): `EVENT_TYPE_ATTACK_IMPACT` to the projectile's event target, object 0
/// the target and objects 1 and up the ids struck, due now. A script projectile has no attack record (result 0), and a result of
/// 0, 3 or 5 sends the event to no one else.
fn raise_impact(world: &mut World, projectile: u32, struck: &[u32]) {
    let now = world.now;
    let Some(o) = world.get(projectile) else { return };
    let (area, at, Some(p)) = (o.area, o.position, o.projectile.clone()) else {
        return;
    };
    if world.object(p.event_target).is_none() {
        return;
    }
    let mut event = impact_event(projectile, &p, area, at);
    event.objects.extend(struck);
    world.queue_to(
        p.event_target,
        crate::vm::events::Queued {
            at: now,
            event,
            script: None,
        },
    );
}

/// The default impact event of a script projectile at `at` (see [`land_projectiles`]).
fn impact_event(id: u32, p: &Projectile, area: u32, at: [f32; 3]) -> EventData {
    let mut e = EventData::new(ATTACK_IMPACT);
    e.creator = id;
    e.target = p.event_target;
    e.objects = vec![p.event_target];
    // A script projectile writes none of the attack record, which is born {0, -1, -1}
    // (0x00697254-0x00697264): int 0 its [0], int 1 its [8] (-1), int 2 the
    // projectile's +0x4B0, 0 (0x007E8838-0x007E886C). FireProjectile (0x00661C70) writes none of it, read.
    e.ints = vec![0, -1, 0];
    // Location 0 is where it is (+0x120), location 1 the model's Y axis (`GetYAxis` 0x004CBD30 of `GetModelRotation`
    // 0x007E6D80): the flight's direction.
    let heading = p.flying.heading();
    e.locations = vec![
        crate::commands::Location {
            area,
            position: at,
            facing: 0.0,
            orientation: None,
        },
        crate::commands::Location {
            area,
            orientation: Some(heading),
            ..Default::default()
        },
    ];
    e
}

/// The projectiles whose flight has ended land (the impact, 0x007E89F0, objects.md): each where it stopped, then is destroyed
/// at once; the exe keeps it `ImpactTimeout` seconds (0 on every spell row read) and plays its cessation
/// (EFFECTS.md:482-528): left for the visuals, not this port step. The event goes to the event
/// target, looked up with `GetObjectById`; with none (OBJECT_INVALID, the default, or an area,
/// the module or the party) nothing is sent, since a script projectile has no owner to fall back
/// on. A custom event of a type not 0 is sent in place of the default, its creator the
/// projectile, nothing added to it. The default is EVENT_TYPE_ATTACK_IMPACT (29, 0x007E87C0):
/// creator the projectile, object 0 the event target, ints 0 to 2 the attack record's result and
/// damage effect and the projectile's +0x4B0, location 0 where it is and location 1 an
/// orientation. A script projectile has no attack record, so object 0 stands alone and the ints are [0, -1, 0] (the
/// record's born values, 0x00697254; FireProjectile's handler leaves the record alone), int 2 being 0 for it, not nType;
/// location 1's orientation is the model's Y axis, the flight's direction (0x007E6D80). A result of 0 (COMBAT_RESULT_INVALID),
/// 3 or 5 sends it to no one else.
/// Both are queued due now, as `AIMaster::AddEventDeltaTime(0, 0, ...)` queues them.
pub(crate) fn land_projectiles(world: &mut World) {
    let now = world.now;
    let mut due: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| {
            world
                .get(id)
                .and_then(|o| o.projectile.as_ref())
                .is_some_and(|p| p.landed)
        })
        .collect();
    due.sort_unstable();
    for id in due {
        let Some(o) = world.get(id) else { continue };
        let (area, Some(p)) = (o.area, o.projectile.clone()) else {
            continue;
        };
        let at = o.position;
        if world.object(p.event_target).is_some() {
            let event = match p.impact.clone().filter(|e| e.kind != 0) {
                Some(mut e) => {
                    e.creator = id;
                    e
                }
                None => impact_event(id, &p, area, at),
            };
            world.queue_to(
                p.event_target,
                crate::vm::events::Queued {
                    at: now,
                    event,
                    script: None,
                },
            );
        }
        world.destroy(id);
    }
}

/// script.ldf's `EVENT_TYPE_ATTACK_IMPACT`.
const ATTACK_IMPACT: i32 = 29;
