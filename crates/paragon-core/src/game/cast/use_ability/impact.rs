use super::{Casting, UseHost, current_of};
use crate::game::Game;
use crate::game::cast::{PROJECTILE_HEIGHT, get_destination};
use crate::game::items;
use crate::math::Vec3;
use crate::world::World;

/// A creature's health, for the trace: property 7.
const PROPERTY_HEALTH: i32 = 7;

/// What the load (`CCCreature::OnAnimEventProjectileLoad` 0x006B6F60, type 0x19) makes an ability's projectile with:
/// its target and point ([`crate::game::effects::projectiles::load_target`]: the command's object 0, none where that
/// object is not active, the point then where it stands), and the hook of its target its start picks
/// ([`crate::game::combat::projectile_manager::start_hook`], 0x00679B10): the projectile's attack record is the
/// constructor's, result 0, so a projectile with a target draws one of the ten hooks by `rand() % 10`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadedShot {
    pub target: u32,
    pub point: Vec3,
    pub hook: u32,
}

/// The result an ability's projectile's attack record has (the constructor's {0, -1, -1}, 0x00697254: the load moves
/// only the cast record into it, 0x006B724E), which its start picks the hook by.
const ABILITY_PROJECTILE_RESULT: i32 = 0;

/// A projectile a use launched (the engine's object made by the creature's slot 61, `0x006B6F60`): what its making
/// needs ([`launch_ability_projectile`](crate::game::effects::projectiles::launch_ability_projectile)) and its launch's
/// sound.
#[derive(Clone, Debug)]
pub struct Launched {
    pub caster: u32,
    pub ability: i32,
    /// The item of an item ability (a grenade): carried to the impact.
    pub item: u32,
    /// The caster's cast record as the launch took it ([`crate::game::combat::ability::launch_record`], 0x006B6F60; the
    /// projectile's +0x488), the reset record where none was handed on: its arrival's impact reads it
    /// ([`crate::game::combat::ability::queue_ability_cast_impact`]).
    pub record: crate::game::combat::CastRecord,
    /// Its prj_base row.
    pub row: i32,
    /// The caster's hook it is held at (abi_base's Crust_ID; 0 the node Prop01).
    pub crust: i32,
    /// Where it flies from: where the caster held it.
    pub start: Vec3,
    pub target: u32,
    /// The target's crust hook it aims at (+0x4A8): the one its start picked ([`LoadedShot`]), 1 once a read of its
    /// destination found the target's model without it ([`get_destination`], 0x007E6F4A).
    pub hook: u32,
    pub from: Vec3,
    pub to: Vec3,
    pub flight: crate::game::combat::ability::Flight,
    pub launched: f32,
    /// The arrival as predicted at the launch (`Flight::seconds_to`, a 60 Hz prediction): for the launch sound's
    /// length; the arrival itself is the projectile's flight's.
    pub arrives: f32,
}
impl Casting {
    /// Hands the caster's record to the projectile when the clip reaches its load event.
    pub(super) fn load_projectile(&mut self, world: &mut World, object: u32, now: f32) {
        if self.load.is_some_and(|at| now >= at) {
            self.load = None;
            // The record copied to the projectile and the caster's reset (CALL 0x006B72A2, CALL 0x006B72B0).
            self.loaded = Some(crate::game::combat::ability::launch_record(world, object));
            // The projectile's target and point as the load reads the command (0x006B7140..0x006B7180), and its start's
            // hook (`AddProjectile` 0x00679EA0 at 0x006B7311, whose synchronous path runs `StartProjectile`
            // 0x00679B10).
            let (target, point) = crate::game::effects::projectiles::load_target(world, self.target, self.point);
            let hook = crate::game::combat::projectile_manager::start_hook(target, ABILITY_PROJECTILE_RESULT, || {
                world.random_mut().crt_rand()
            });
            self.shot = Some(LoadedShot { target, point, hook });
            // The look-at's loaded set from 0x006B72DD, until the launch clears it (`RaiseProjectileLaunched`
            // 0x006AFA40).
            if let Some(o) = world.loaded_shots_mut(object) {
                o.load_look_at(); // the stores at 0x006B72DD of 0x006B6F60
            }
        }
    }
    /// The cast's impact: a projectile launched, or CAST_IMPACT queued now.
    pub(super) fn impact(&self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> Option<Launched> {
        let now = host.now();
        let (ability, target) = (self.ability, self.target);
        // The point kept: a ground target's, else the object target's place when last seen.
        let kept = if target == crate::scripting::value::OBJECT_INVALID {
            self.point
        } else {
            self.seen
        };
        if let Some(flight) = self.flight {
            // The load's target, point and hook (always due by the launch); a target the load found inactive is none,
            // its point where it stood then.
            let shot = self.shot.unwrap_or(LoadedShot {
                target,
                point: kept,
                hook: 0,
            });
            let (target, kept) = if shot.target == target {
                (target, kept)
            } else {
                (shot.target, shot.point)
            };
            // Where the projectile flies to (`CProjectile::GetDestination` 0x007E7120), from the hook its start picked.
            let mut hook = shot.hook;
            let to = get_destination(game.world, target, &mut hook, kept);
            if self.row.flags & 1 != 0 {
                // A weapon-path projectile (an archer's talent): its arrow is spent as an attack's is.
                items::equipment::shot_fired(game, object);
            }
            // The record was handed on at the load (0x006B6F60, `Casting::load`, always due by the launch); the
            // launch's event reads it (0x006AFA97), not the use (slot 55's call, 0x00694F3A).
            crate::game::combat::ability::projectile_launched(game, object, self.loaded.as_ref());
            let record = self.loaded.unwrap_or(crate::game::combat::CastRecord::RESET);
            let from = host.here();
            let distance = from.xy().distance(to.xy());
            let seconds = flight.seconds_to(distance);
            host.say(format!(
                "{now:.2} s: object {object} launches projectile {} of ability {ability} at {target}: {distance:.1} m, {seconds:.2} s",
                self.row.projectile
            ));
            let start = from + Vec3::Z * PROJECTILE_HEIGHT;
            return Some(Launched {
                caster: object,
                ability,
                item: self.item,
                record,
                row: self.row.projectile,
                crust: self.row.crust,
                start,
                target,
                hook,
                from,
                to,
                flight,
                launched: now,
                arrives: now + seconds,
            });
        }
        let health = current_of(game.world, target, PROPERTY_HEALTH);
        if self.row.cast_anim > 0 {
            // A cast clip's impact is its animation's (its event 7, or event 9 with no projectile: 0x006B6F60 goes to
            // 0x006AF430(0)), raised from the cast record SetAbilityResult filled, `nHit` from 1; none when the record
            // is empty (ABILITIES.md, ANIMATION.md "Impact timing"). The impact has no int 3 here: int 3 is set only
            // when the record's event string is not empty (0x006AF53D), which only an event 7 assigns
            // (`OnAnimationEvent` 0x006C0C63) and `CastRecord::Reset` (0x00695420) empties; no event 7 has run on this
            // path, as 0x006AF430(0)'s.
            let raised = crate::game::combat::ability::animation_impact(game.world, game.tables(), object, "");
            host.say(format!(
                "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} of its cast clip (raised {raised}) at {target} (health {health:?})"
            ));
            return None;
        }
        // No cast clip: the use raises its impact itself (sub-action 8, 0x007A7440), from the cast record CAST_START's
        // SetAbilityResult filled, not from the use. No projectile flies, so no hook node is read.
        crate::game::combat::ability::cast_impact(game, object);
        host.say(format!(
            "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} at {target} (health {health:?})"
        ));
        None
    }
}
