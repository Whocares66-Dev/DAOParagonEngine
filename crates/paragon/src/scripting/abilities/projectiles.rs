//! Advance projectile flight and hand off impact sounds and drawings.

use crate::audio::creature_sound::ProjectileSound;
use crate::input::controls::HeldShapes;
use crate::movement::ground::Ground;
use crate::render::arrows::ArrowSeen;
use crate::scripting::rules;
use crate::vector::ToGlam;
use bevy::prelude::*;
use paragon_core::world::World;

#[derive(Resource, Default)]
pub(in crate::scripting) struct ProjectileShapes(Option<crate::input::controls::HeldShapes>);

pub(in crate::scripting) fn failed_uses_waiting(
    failed: Option<Res<Messages<paragon_core::game::cast::use_ability::FailedUse>>>,
) -> bool {
    failed.is_some_and(|failed| !failed.is_empty())
}

/// Failed casts remove conjure effects before the projectile pass reads the scene.
pub(in crate::scripting) fn clear_failed_uses(world: &mut bevy::ecs::world::World) {
    rules::with_game(world, |f| {
        paragon_core::game::cast::use_ability::take_failed_uses(&mut f.game);
    });
}

pub(in crate::scripting) fn read_projectile_shapes(
    time: Option<Res<Time>>,
    clock: Option<Res<paragon_core::world::state::timer::WorldClock>>,
    mode: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
    install: Option<Res<crate::world::level::Install>>,
    shapes: crate::input::controls::CreatureShapes,
    projectiles: Query<(), With<paragon_core::game::effects::projectiles::Projectile>>,
    mut frame: ResMut<ProjectileShapes>,
) {
    // ClientAIMaster flies projectiles only when its world update runs and game time passes.
    frame.0 = match (time, clock, mode, install) {
        (Some(time), Some(clock), Some(mode), Some(_))
            if time.delta_secs() > 0.0
                && mode.runs_world()
                && !clock.world_held()
                && !clock.paused()
                && !projectiles.is_empty() =>
        {
            Some(shapes.held())
        }
        _ => None,
    };
}

/// The parts of a use of an ability that are not a creature's update, each frame before the creatures' updates: the
/// melee rings' sweep (Paragon's catch of the releases its own command ends miss) and the projectile manager's update
/// (`CProjectileManager::Update` 0x00679D20: every projectile's flight, impact and arrival, core's), heard and drawn
/// from what it tells ([`ProjectileFrame`]).
pub(in crate::scripting) fn abilities_frame(world: &mut bevy::ecs::world::World, mut output: Local<ProjectileOutput>) {
    let Some(shapes) = world.resource_mut::<ProjectileShapes>().0.take() else {
        return;
    };
    let Some(install) = crate::world::level::Install::of(world) else {
        return;
    };
    // Every projectile flies as its own object, swept by the level's ray (0x007E9170) and its objects' shapes.
    let ground = Ground::walk_of(world).cloned();
    let mut frame = ProjectileFrame {
        ground: ground.as_ref(),
        shapes: &shapes,
        install: &install,
        output: &mut output,
    };
    rules::with_game(world, |f| {
        paragon_core::game::combat::projectile_manager::update_projectiles(&mut f.game, &mut frame);
    });
    world.write_message_batch(output.sounds.drain(..));
    world.write_message_batch(output.arrived.drain(..));
}

#[derive(Default)]
pub(in crate::scripting) struct ProjectileOutput {
    sounds: Vec<ProjectileSound>,
    arrived: Vec<ArrowSeen>,
}

/// What the projectile manager's update asks of the frame and tells it
/// ([`paragon_core::game::effects::projectiles::ProjectileHost`]).
struct ProjectileFrame<'a> {
    ground: Option<&'a Ground>,
    shapes: &'a HeldShapes,
    install: &'a paragon_assets::Index,
    output: &'a mut ProjectileOutput,
}

impl paragon_core::game::effects::projectiles::ProjectileHost for ProjectileFrame<'_> {
    fn ray(
        &mut self,
        from: paragon_core::math::Vec3,
        to: paragon_core::math::Vec3,
        mask: u32,
    ) -> Option<(paragon_core::math::Vec3, paragon_core::game::combat::projectile::Struck)> {
        self.ground
            .and_then(|g| g.arrow_ray(from.to_array(), to.to_array(), mask))
            .map(|(at, struck)| (paragon_core::math::Vec3::from_array(at), struck))
    }

    // The level's placeables and creatures in order along the ray, with placeables first on ties.
    fn objects(
        &mut self,
        world: &World,
        from: paragon_core::math::Vec3,
        to: paragon_core::math::Vec3,
        mask: u32,
    ) -> Vec<u32> {
        let (from, to) = (from.to_array(), to.to_array());
        let mut hits = self.ground.map_or_else(Vec::new, |g| g.object_ids(from, to, mask));
        let creature_hits = self.shapes.object_ids(world, self.install, from, to, mask);
        if hits.is_empty() {
            return creature_hits.into_iter().map(|(_, id)| id).collect();
        }
        hits.extend(creature_hits);
        hits.sort_by(|x, y| x.0.total_cmp(&y.0));
        hits.into_iter().map(|(_, id)| id).collect()
    }

    fn met_wall(
        &mut self,
        p: &paragon_core::game::effects::projectiles::Projectile,
        at: paragon_core::math::Vec3,
        surface: i32,
    ) {
        self.output.sounds.push(ProjectileSound {
            shooter: p.owner,
            target: p.target,
            row: p.kind,
            phase: crate::audio::creature_sound::ProjectilePhase::Wall { at: at.glam(), surface },
        });
    }

    /// Its flight sound stopped and its impact heard on what it ended on (`Arrive` 0x007E90B0 at 0x007E9147); a
    /// creature's projectile is left where it stopped, or stuck in what it ended on, for its drawing
    /// (render/arrows.rs).
    fn ended(
        &mut self,
        world: &World,
        id: u32,
        p: &paragon_core::game::effects::projectiles::Projectile,
        arrival: Option<paragon_core::game::effects::projectiles::Arrived>,
    ) {
        let at = arrival.as_ref().map_or(p.flying.at, |a| a.at);
        let on = arrival.and_then(|a| a.on);
        self.output.sounds.push(ProjectileSound {
            shooter: p.owner,
            target: p.target,
            row: p.kind,
            phase: crate::audio::creature_sound::ProjectilePhase::Arrived {
                ended: on.as_ref().map(|(object, _)| (*object, at.glam())),
            },
        });
        if !world
            .get(p.owner)
            .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Creature)
        {
            return;
        }
        let heading = Some(p.flying.heading().glam())
            .filter(|h| *h != Vec3::ZERO)
            .unwrap_or(Vec3::Y);
        self.output.arrived.push(ArrowSeen {
            shooter: p.owner,
            key: id,
            row: p.kind,
            crust: p.crust,
            phase: crate::render::arrows::ArrowPhase::Arrived {
                at: at.glam(),
                heading,
                target: on.filter(|(_, arrival)| arrival.stick).map(|(object, _)| object),
                kept: p.blocked_or_missed(),
                // A hook of 0 is none picked: the model's CrustHook1 is the one aimed at (0x007E6F4A).
                hook: if p.hook == 0 { 1 } else { p.hook },
            },
        });
    }
}

/// The launch of a projectile a use launched heard: from where it was made (its caster's hold node, core's
/// `launch_ability_projectile`) to where it was aimed. Its flight and its drawing are the world object's
/// (`abilities_frame`, render/arrows.rs).
pub(in crate::scripting) fn projectile_launched_sound(
    world: &World,
    sounds: &mut Vec<crate::audio::creature_sound::ProjectileSound>,
    projectile: u32,
    launched: &paragon_core::game::cast::use_ability::Launched,
) {
    let from = world.place(projectile).map_or(launched.start, |at| at.position);
    sounds.push(crate::audio::creature_sound::ProjectileSound {
        shooter: launched.caster,
        target: launched.target,
        row: launched.row,
        phase: crate::audio::creature_sound::ProjectilePhase::Launched {
            from: from.glam(),
            to: launched.to.glam(),
            seconds: launched.arrives - launched.launched,
        },
    });
}
