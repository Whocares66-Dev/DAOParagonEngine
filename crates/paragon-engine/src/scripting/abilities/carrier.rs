//! Connect ability and attack rules to the caster and the scene.

use super::{
    Caster,
    timing::{animation_seconds_of, cast_command_seconds_of, own_cast_timing},
};
use crate::scripting::ScriptTrace;
use crate::scripting::attack::shot_sight;
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::game::carrier::CarrierHost;
use paragon_core::game::cast::use_ability::{OwnCast, UseHost};
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::World;

/// Shared body and scene for attack and ability commands.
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

    fn clip(&self, row: i32) -> Option<f32> {
        self.body.clip(row).map(|(_, length)| length)
    }

    fn cast_events(&self, row: i32) -> [Option<f32>; 3] {
        self.body.cast_events(self.install, row)
    }

    fn overlay_stance(&mut self, world: &mut World, object: u32, drawn: bool) {
        let (Some(holder), Some(drawing), Some(performer)) = (
            world.entity_of(object),
            self.body.drawing,
            self.body.performer.as_deref_mut(),
        ) else {
            return;
        };
        // An overlay only changes the weight of its own node. Borrow the live
        // player for that operation so no snapshot can replace the main clip.
        let Ok([holder, mut drawing]) = world.ecs_mut().get_entity_mut([holder, drawing]) else {
            return;
        };
        if let (Some(creature), Some(mut player)) = (
            holder.get::<paragon_core::game::combat::CreatureData>(),
            drawing.get_mut::<AnimationPlayer>(),
        ) {
            let mode = if drawn { 1 } else { 2 };
            crate::scripting::performer::weapons::set_weapon_state(creature, performer, &mut player, mode, self.now);
        }
    }

    fn full_stance(&mut self, world: &mut World, object: u32, drawn: bool) -> Option<f32> {
        let data = crate::scripting::install_data::InstallData::new(self.install, self.talks);
        self.body.full_stance(world, &data, object, drawn, self.now)
    }

    fn stop_left(&self, world: &World, object: u32) -> f32 {
        crate::scripting::approach::stop_left(
            self.install,
            world,
            object,
            self.body.tree,
            &*self.body.walker,
            self.body.performer.as_deref(),
        )
    }

    fn turn_toward(&mut self, way: CoreVec3, drawn: bool, ms: f32) {
        self.body.walker.turn_toward_update(drawn, way, ms as i32); // 0x007A534E
    }

    fn turn_done(&mut self) {
        self.body.walker.turning = None;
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
        self.body.performer.is_some()
    }

    fn drop_walk(&mut self) {
        self.body.walker.drop_walk();
    }

    fn hand_back(&mut self, _until: Option<(f32, i32)>) {
        // A successful UseAbilityEnd (0x00746BA0) issues no pause. AnimationDone
        // follows the body's next row, even if the cast started in this step.
        let walker = &mut self.body.walker;
        if walker.driven {
            walker.path.clear();
            walker.next = 0;
        } else {
            walker.drop_walk();
        }
    }

    fn own_cast_timing(&self, world: &World, object: u32, row: i32) -> Option<OwnCast> {
        let trees = self.body.performer.as_ref().map(|p| p.clips.trees());
        own_cast_timing(self.install, self.talks, world, object, row, self.body.tree, trees)
    }

    fn cast_command_seconds(&self, world: &World, object: u32, row: i32) -> f32 {
        let trees = self.body.performer.as_ref().map(|p| p.clips.trees());
        cast_command_seconds_of(self.install, self.talks, world, object, row, self.body.tree, trees)
    }

    fn animation_length(&self, world: &World, object: u32, row: i32) -> f32 {
        let trees = self.body.performer.as_ref().map(|p| p.clips.trees());
        animation_seconds_of(self.install, self.talks, world, object, row, self.body.tree, trees)
    }
}
