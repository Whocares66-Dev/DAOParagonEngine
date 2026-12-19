//! Connect ability and attack rules to the caster and the scene.

use super::{
    Caster,
    timing::{animation_seconds_of, cast_command_seconds_of},
};
use crate::scripting::ScriptTrace;
use crate::scripting::attack::shot_sight;
use crate::vector::ToCore;
use bevy::prelude::info;
use paragon_core::game::Game;
use paragon_core::game::carrier::CarrierHost;
use paragon_core::game::cast::use_ability::UseHost;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::World;

/// Shared attack and ability host, backed by the frame and the creature's own components.
pub(in crate::scripting) struct Host<'a, 'b> {
    pub(in crate::scripting) ground: Option<&'a crate::movement::ground::Ground>,
    pub(in crate::scripting) now: f32,
    pub(in crate::scripting) ms: f32,
    pub(in crate::scripting) install: &'a paragon_assets::Index,
    pub(in crate::scripting) talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    pub(in crate::scripting) trace: &'a mut ScriptTrace,
    pub(in crate::scripting) log: bool,
    pub(in crate::scripting) body: &'a mut Caster<'b>,
}

impl CarrierHost for Host<'_, '_> {
    fn now(&self) -> f32 {
        self.now
    }

    fn ms(&self) -> f32 {
        self.ms
    }

    fn say(&mut self, line: String) {
        if self.log {
            info!("{line}");
        }
        self.trace.push(line);
    }

    fn here(&self) -> CoreVec3 {
        self.body.at.translation.core()
    }

    fn orientation(&self) -> paragon_core::math::Vec3 {
        self.body.walker.orientation
    }

    fn clip(&self, world: &World, row: i32) -> Option<f32> {
        self.body.performer(world)?.clips.get(&row).map(|&(_, length)| length)
    }

    fn animation_length(&self, world: &World, object: u32, row: i32) -> f32 {
        let trees = self.body.performer(world).map(|p| p.clips.trees());
        animation_seconds_of(self.install, self.talks, world, object, row, self.body.tree, trees)
    }

    fn overlay_stance(&mut self, world: &mut World, object: u32, drawn: bool) {
        if let Some(drawing) = self.body.drawing {
            let mode = if drawn { 1 } else { 2 };
            crate::scripting::performer::combat_moves::drive_weapon_state(world.ecs_mut(), drawing, object, mode);
        }
    }

    fn full_stance(&mut self, world: &mut World, object: u32, drawn: bool) -> Option<f32> {
        let data = crate::scripting::install_data::InstallData::new(self.install, self.talks);
        self.body.full_stance(world, &data, object, drawn)
    }

    fn stop_left(&self, world: &World, object: u32) -> f32 {
        crate::scripting::approach::stop_left(
            self.install,
            world,
            object,
            self.body.tree,
            &*self.body.walker,
            self.body.performer(world),
        )
    }

    fn turn_toward(&mut self, game: &Game<'_>, object: u32, way: CoreVec3, drawn: bool, ms: f32) {
        // `SetDesiredFacing` at 0x007A5336 and, for a controller not drawn (0x007A534A), its update at 0x007A53D6. The
        // update's pace reads the controller's combat-speed flag (+0xF9), which the creature's drawing holds with its
        // combat trees, as the command steps' host answers it (`CommandHost::combat_speed`).
        let world = &*game.world;
        let combat_speed = self.body.performer(world).map_or_else(
            || world.creature(object).is_some_and(|c| c.combat.state().is_in_combat()),
            crate::scripting::performer::Performer::in_combat,
        );
        self.body
            .walker
            .turn_toward_step(game, object, way, drawn, ms as i32, combat_speed);
    }

    fn turn_done(&mut self) {
        // `ClearMoveTarget` at 0x007A53FC and `RequestStop` at 0x007A5403.
        self.body.walker.turn_toward_done();
    }

    fn shot_sight(
        &self,
        ray: Option<paragon_core::game::combat::attack::line_of_sight::SightRay>,
        target: u32,
    ) -> bool {
        shot_sight(self.ground, ray, target)
    }

    fn point_sight(&self, ray: paragon_core::game::combat::attack::line_of_sight::SightRay) -> bool {
        // `Combat::LineOfSightToPoint` (0x0067C700, raising 0x0067C610 at 0x0067C73A): the ray to the point, nothing
        // ignored; clear where the level has no collision.
        self.ground.is_none_or(|g| {
            g.attack_sight(
                ray.from.to_array(),
                ray.to.to_array(),
                paragon_core::game::combat::attack::line_of_sight::NO_IGNORE,
                ray.end.to_array(),
                ray.mask,
            )
        })
    }
}

impl UseHost for Host<'_, '_> {
    fn plays_clips(&self) -> bool {
        self.body.drawing.is_some()
    }

    fn drop_walk(&mut self) {
        self.body.walker.drop_walk();
    }

    fn cast_command_seconds(&self, world: &World, object: u32, row: i32) -> f32 {
        let trees = self.body.performer(world).map(|p| p.clips.trees());
        cast_command_seconds_of(self.install, self.talks, world, object, row, self.body.tree, trees)
    }
}
