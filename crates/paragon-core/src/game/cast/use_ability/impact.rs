use super::{Casting, UseHost, current_of};
use crate::game::Game;
use crate::game::cast::{PROJECTILE_HEIGHT, get_destination};
use crate::game::effects::projectiles;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;

/// A creature's health, for the trace: property 7.
const PROPERTY_HEALTH: i32 = 7;

/// What the load (`CCCreature::OnAnimEventProjectileLoad` 0x006B6F60, type 0x19) made an ability's projectile with:
/// its target and point ([`crate::game::effects::projectiles::load_projectile`]: the command's object 0, none where that
/// object is not active, the point then where it stands), kept on the projectile as its destination's fallback
/// (`CProjectile::GetDestination` 0x007E7120, CProjectile.cpp:395-418), and the hook of its target its start picked
/// ([`crate::game::combat::projectile_manager::start_hook`], 0x00679B10).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadedShot {
    pub target: u32,
    pub point: Vec3,
    pub hook: u32,
}

/// A projectile a use launched, for its launch's sound: the queued projectile the load made
/// ([`crate::game::effects::projectiles::load_projectile`]) and now flying.
#[derive(Clone, Debug)]
pub struct Launched {
    pub projectile: u32,
    pub caster: u32,
    /// Its prj_base row.
    pub row: i32,
    /// Where it flies from: where the caster held it.
    pub start: Vec3,
    pub target: u32,
    /// Where it is aimed at its launch (`CProjectile::GetDestination` 0x007E7120): the target's hook, else the load's
    /// point.
    pub to: Vec3,
    pub launched: f32,
    /// The arrival as predicted at the launch (`Flight::seconds_to`, a 60 Hz prediction): for the launch sound's
    /// length; the arrival itself is the projectile's flight's.
    pub arrives: f32,
}
impl Casting {
    /// At the clip's load event (`CCCreature::OnAnimEventProjectileLoad` 0x006B6F60): the projectile made and held
    /// at the caster's hand and queued on it, the caster's cast record handed to it and reset
    /// ([`crate::game::effects::projectiles::load_projectile`]), the look-at's loaded set.
    pub(super) fn load_projectile(&mut self, world: &mut World, tables: &dyn Data, object: u32, now: f32) {
        if self.load.is_some_and(|at| now >= at) {
            self.load = None;
            let (target, point, row) = (self.target, self.point, self.row);
            let made = projectiles::load_projectile(world, tables, object, target, point, row.projectile, Some(&row));
            self.shot = made.and_then(|id| world.projectile(id)).map(|p| LoadedShot {
                target: p.target,
                point: p.point,
                hook: p.hook,
            });
        }
    }
    /// The cast's impact: a projectile launched, or CAST_IMPACT queued now.
    pub(super) fn impact(&self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> Option<Launched> {
        let now = host.now();
        let (ability, target) = (self.ability, self.target);
        if let Some(flight) = self.flight {
            // `RaiseProjectileLaunched` (0x006AFA40, CCCreature.cpp:7617-7639): the oldest projectile the caster loaded
            // launched, its event reading the cast record the load handed it (0x006AFA8F); none loaded, none launched.
            let shot = self.shot?;
            let record = game
                .world
                .loaded_shots(object)
                .and_then(|o| o.queue.first().copied())
                .and_then(|id| game.world.projectile(id))
                .and_then(|p| p.ability);
            let projectile = crate::game::combat::ability::projectile_launched(game, object, record.as_ref())?;
            // `CCObject::RaiseProjectileLaunched` (0x006985A0, CCObject.cpp:2149-2162): it flies, and one made from
            // ammunition spends one.
            projectiles::launch_projectile(game, projectile);
            // Where it is aimed now (`CProjectile::GetDestination` 0x007E7120): the target's hook, else the load's
            // point, which stays the projectile's own fallback.
            let mut hook = shot.hook;
            let to = get_destination(game.world, shot.target, &mut hook, shot.point);
            let from = host.here();
            let distance = from.xy().distance(to.xy());
            let seconds = flight.seconds_to(distance);
            host.say(format!(
                "{now:.2} s: object {object} launches projectile {} of ability {ability} at {}: {distance:.1} m, {seconds:.2} s",
                self.row.projectile, shot.target
            ));
            return Some(Launched {
                projectile,
                caster: object,
                row: self.row.projectile,
                start: from + Vec3::Z * PROJECTILE_HEIGHT,
                target: shot.target,
                to,
                launched: now,
                arrives: now + seconds,
            });
        }
        let health = current_of(game.world, target, PROPERTY_HEALTH);
        if self.row.cast_anim > 0 {
            // Consume one mark per impact, including empty strings and simultaneous hits.
            // Event 9 and synthetic impacts have no event 7 text.
            let text = game
                .world
                .orders_mut(object)
                .and_then(|orders| orders.cast_impact_texts.next())
                .unwrap_or_default();
            let raised = crate::game::combat::ability::animation_impact(game.world, game.tables, object, &text);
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
