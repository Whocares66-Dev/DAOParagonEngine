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

pub(in crate::scripting) fn read_projectile_shapes(
    time: Option<Res<Time>>,
    clock: Option<Res<paragon_core::world::state::timer::WorldClock>>,
    mode: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
    install: Option<Res<crate::world::level::Install>>,
    shapes: crate::input::controls::CreatureShapes,
    projectiles: Query<(), With<paragon_core::game::effects::projectiles::Projectile>>,
    mut frame: ResMut<ProjectileShapes>,
) {
    // ClientAIMaster flies projectiles only when its world update runs and game time passes: core's one gate
    // (`projectile_update_secs`), the same the frame's walk asks.
    frame.0 = match (time, clock, mode, install) {
        (Some(time), Some(clock), Some(mode), Some(_))
            if paragon_core::world::state::client_master::projectile_update_secs(&mode, &clock, time.delta_secs())
                .is_some()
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
    let ground = world.get_resource::<Ground>().cloned();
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
        let data = crate::scripting::install_data::InstallData::new(self.install, None);
        let material = paragon_core::tables::prj_base::sound_mat_type(&data, p.kind);
        if let Some(path) = paragon_core::audio::materials::wall_impact(&data, material, surface) {
            self.output.sounds.push(ProjectileSound { path, at: at.glam() });
        }
    }

    /// Its flight sound stopped and its impact heard on what it ended on (`CProjectile::Arrive` 0x007E90B0 at
    /// 0x007E9147); every projectile (creature, placeable, or script) is left where it stopped or stuck in what it
    /// ended on (`CProjectile::StickInTarget` 0x007E79D0), for its drawing (`render/arrows`).
    fn ended(
        &mut self,
        _world: &World,
        id: u32,
        p: &paragon_core::game::effects::projectiles::Projectile,
        arrival: Option<paragon_core::game::effects::projectiles::Arrived>,
    ) {
        let at = arrival.as_ref().map_or(p.flying.at, |a| a.at);
        let on = arrival.and_then(|a| a.on);
        let target = on.and_then(|(object, hit)| {
            if let Some(path) = hit.impact_sound {
                self.output.sounds.push(ProjectileSound { path, at: at.glam() });
            }
            hit.stick.then_some(object)
        });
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
                target,
                kept: p.blocked_or_missed(),
                // A hook of 0 is none picked: the model's CrustHook1 is the one aimed at (0x007E6F4A).
                hook: if p.hook == 0 { 1 } else { p.hook },
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::arrows::ArrowPhase;
    use paragon_core::game::effects::projectiles::{Arrived, Projectile, ProjectileArrival, ProjectileHost};
    use paragon_core::math::Vec3 as CoreVec3;
    use paragon_core::scripting::value::OBJECT_INVALID;
    use paragon_core::world::state::object::ObjectType;

    /// `CProjectile::Arrive` (0x007E90B0) calls `StickInTarget` (0x007E79D0) regardless of whether the caster is a
    /// creature, a placeable, or invalid (script shot), so `ProjectileFrame::ended` emits `ArrowPhase::Arrived` for
    /// every projectile.
    #[test]
    fn ended_emits_arrived_for_placeable_and_ownerless_projectiles() {
        let install =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-ended-projectiles"), None, None).unwrap();
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "", "", world.module(), CoreVec3::ZERO);
        let ballista = world.add(ObjectType::Placeable, "ballista", "", area, CoreVec3::ZERO);
        let victim = world.add(ObjectType::Creature, "victim", "", area, CoreVec3::ZERO);
        let mut output = ProjectileOutput::default();
        let mut ecs = bevy::ecs::world::World::new();
        let mut state = bevy::ecs::system::SystemState::<crate::input::controls::CreatureShapes>::new(&mut ecs);
        let shapes = state.get(&ecs).expect("CreatureShapes").held();
        let mut frame = ProjectileFrame {
            ground: None,
            shapes: &shapes,
            install: &install,
            output: &mut output,
        };
        for (id, owner) in [(101, ballista), (102, OBJECT_INVALID)] {
            let p = Projectile {
                owner,
                kind: 7,
                hook: 3,
                ..Projectile::default()
            };
            frame.ended(
                &world,
                id,
                &p,
                Some(Arrived {
                    on: Some((
                        victim,
                        ProjectileArrival {
                            stick: true,
                            impact_sound: None,
                        },
                    )),
                    at: CoreVec3::new(1.0, 2.0, 3.0),
                }),
            );
        }
        assert_eq!(output.arrived.len(), 2);
        assert_eq!((output.arrived[0].shooter, output.arrived[0].key), (ballista, 101));
        assert_eq!(
            (output.arrived[1].shooter, output.arrived[1].key),
            (OBJECT_INVALID, 102)
        );
        for ev in &output.arrived {
            assert!(matches!(
                ev.phase,
                ArrowPhase::Arrived {
                    target: Some(t),
                    hook: 3,
                    ..
                } if t == victim
            ));
        }
    }
}
