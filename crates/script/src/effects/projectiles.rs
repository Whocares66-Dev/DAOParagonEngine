//! Projectiles: fired by the scripts, flown and landed on their event's target.

use crate::vm::events::EventData;
use crate::vm::functions::Functions;
use crate::vm::value::OBJECT_INVALID;
use crate::world::{ObjectType, World};

impl Functions<'_> {
    /// A projectile a script fires (FireProjectile, FireHomingProjectile: the shared handler
    /// 0x00661C70, DAOLib dev/script_commands/objects.md): none for nType 0 (OBJECT_INVALID);
    /// else a `CProjectile` with the fields the handler writes, its owner none (-1, never set),
    /// pushed by its id. Its flight is prj_base's row nType (ability.rs's `Flight`): it lands
    /// when it has flown from its source to the target point, or to the homing target where it
    /// stands now (the exe homes: the destination is re-read each update, COMBAT.md:149-158, 0x007E7120;
    /// the port flies straight, the target's later moves not followed: the arrow sweep's and the visuals' to
    /// bring in, not this port step's; the wide angle's arc is inferred, objects.md:163). With no tables at hand it lands
    /// at once. It is put in no area (objects.md, "A projectile is put in no area", read 2026-10-29 by lib-agent-2): the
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
        let aim = self.world.get(target).map_or(point, |o| o.position);
        let distance = (0..3).map(|i| (aim[i] - source[i]).powi(2)).sum::<f32>().sqrt();
        let seconds = self
            .data
            .and_then(|d| crate::combat::ability::Flight::read(d, kind))
            .map_or(0.0, |f| f.seconds_to(distance));
        let lands_at = self.world.now + f64::from(seconds);
        let id = self.world.add(ObjectType::Projectile, "", "", OBJECT_INVALID, source);
        if let Some(o) = self.world.get_mut(id) {
            o.projectile = Some(Projectile {
                kind,
                point,
                target,
                crust,
                wide_angle,
                event_target,
                impact: None,
                lands_at,
            });
        }
        id
    }
}

/// A projectile a script fired, as the `CProjectile` (0x007E8410) keeps what the script handler
/// writes (DAOLib dev/script_commands/objects.md): its prj_base row (+0x4A4), the target point
/// (+0x4E0) and object (+0x4C0, none for FireProjectile), the crust effect (+0x4AC, the effect the start 0x007E7062
/// makes and keeps at +0x480), the wide angle (+0x4B9), the event target (+0x4C4), the custom impact event (+0x4F4,
/// SetProjectileImpactEvent's), and when its flight ends. Its source position (+0x4D0) is the object's position. The
/// caster's crust hook (+0x4B4, read only by the hold-node function 0x007E6DA0) keeps the constructor's 2 and is not
/// kept here: a script projectile has no caster (owner +0x4BC -1), so no hold node, and its model sits at its source
/// (objects.md, "The crust is two fields", read 2026-10-29 by lib-agent-2).
#[derive(Clone, Debug, PartialEq)]
pub struct Projectile {
    pub kind: i32,
    pub point: [f32; 3],
    pub target: u32,
    pub crust: i32,
    pub wide_angle: bool,
    pub event_target: u32,
    pub impact: Option<EventData>,
    pub lands_at: f64,
}

/// The projectiles whose flight has ended land (the impact, 0x007E89F0, objects.md): each at
/// the homing target where that is still there, else at its target point, then is destroyed
/// at once; the exe keeps it `ImpactTimeout` seconds (0 on every spell row read) and plays its cessation
/// (EFFECTS.md:482-528): left for the visuals, not this port step. The event goes to the event
/// target, looked up with `GetObjectById`; with none (OBJECT_INVALID, the default, or an area,
/// the module or the party) nothing is sent, since a script projectile has no owner to fall back
/// on. A custom event of a type not 0 is sent in place of the default, its creator the
/// projectile, nothing added to it. The default is EVENT_TYPE_ATTACK_IMPACT (29, 0x007E87C0):
/// creator the projectile, object 0 the event target, ints 0 to 2 the attack record's result and
/// damage effect and the projectile's +0x4B0, location 0 where it is and location 1 an
/// orientation. A script projectile hits nothing and has no attack record, so object 0 stands
/// alone and the ints are [0, -1, 0] (the record's born values, 0x00697254; inferred that FireProjectile's handler
/// leaves the record alone), int 2 being 0 for it, not nType; location 1's orientation
/// (0x007E6D80) is not read: none. A result of 0 (COMBAT_RESULT_INVALID) sends it to no one else.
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
                .is_some_and(|p| p.lands_at <= now)
        })
        .collect();
    due.sort_unstable();
    for id in due {
        let Some(o) = world.get(id) else { continue };
        let (area, Some(p)) = (o.area, o.projectile.clone()) else {
            continue;
        };
        let at = world.get(p.target).map_or(p.point, |t| t.position);
        if world.object(p.event_target).is_some() {
            let event = match p.impact.filter(|e| e.kind != 0) {
                Some(mut e) => {
                    e.creator = id;
                    e
                }
                None => {
                    let mut e = EventData::new(ATTACK_IMPACT);
                    e.creator = id;
                    e.target = p.event_target;
                    e.objects = vec![p.event_target];
                    // A script projectile writes none of the attack record, which is born {0, -1, -1}
                    // (0x00697254-0x00697264): int 0 its [0], int 1 its [8] (-1), int 2 the
                    // projectile's +0x4B0, 0 (0x007E8838-0x007E886C). inferred that 0x00661C70 touches none.
                    e.ints = vec![0, -1, 0];
                    e.locations = vec![
                        crate::commands::Location {
                            area,
                            position: at,
                            facing: 0.0,
                            orientation: None,
                        },
                        crate::commands::Location {
                            area,
                            ..Default::default()
                        },
                    ];
                    e
                }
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
