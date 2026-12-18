//! Adapt the carrier callbacks that need the rules world and mutable body state at once.

use super::{CommandBody, RulesWorld};
use crate::creature::clipset::ClipSet;
use crate::scripting::ScriptTrace;
use crate::scripting::abilities::{Caster, Host};
use crate::scripting::performer::Performer;
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::Game;
use paragon_core::game::carrier::CarrierHost;
use paragon_core::game::cast::use_ability::UseHost;
use paragon_core::game::combat::attack::line_of_sight::SightRay;
use paragon_core::game::data_arrays::DataArrays;
use paragon_core::game::swing::carry_out::AttackHost;
use paragon_core::math::Vec3 as CoreVec3;

/// Only the stance request is written back. Main clips and weapon overlays use the live
/// drawing so a carrier cannot overwrite plays issued by rules or scripts during its turn.
struct CarrierAnimation {
    performer: Performer,
}

impl CarrierAnimation {
    fn read(world: &RulesWorld, drawing: Entity, holder: Entity) -> Option<Self> {
        let world = world.ecs();
        let source = world.get::<Performer>(drawing)?;
        let mut performer = Performer::new(source.pause, Default::default());
        performer.clips.clone_from(&source.clips);
        performer.kinds.clone_from(&source.kinds);
        performer.walk = source.walk;
        performer.run = source.run;
        performer.stance_wanted = source.stance_wanted;
        world.get::<PlayingRows>(holder)?;
        world.get::<ClipSet>(drawing)?;
        world.get::<AnimationPlayer>(drawing)?;
        Some(Self { performer })
    }

    fn apply(self, world: &mut RulesWorld, drawing: Entity) {
        let world = world.ecs_mut();
        if let Some(mut performer) = world.get_mut::<Performer>(drawing)
            && performer.stance_wanted != self.performer.stance_wanted
        {
            performer.stance_wanted = self.performer.stance_wanted;
        }
    }
}

impl CommandBody<'_> {
    pub(super) fn sheathe(&self, world: &mut RulesWorld, object: u32, request: &DataArrays) -> Option<f32> {
        let mut animation = CarrierAnimation::read(world, self.entity, self.holder)?;
        let seconds = crate::scripting::performer::weapons::sheathing(
            world,
            &crate::scripting::install_data::InstallData::new(self.install, self.talks),
            &mut animation.performer,
            object,
            request,
            self.entity,
        );
        animation.apply(world, self.entity);
        seconds
    }

    fn with_carrier(
        &mut self,
        game: &mut Game<'_>,
        now: f32,
        ms: f32,
        run: impl FnOnce(&mut Game<'_>, &mut Carrier<'_, '_>),
    ) {
        let Some(mut animation) = CarrierAnimation::read(game.world, self.entity, self.holder) else {
            return;
        };
        // Keep command and carrier lines in the order they were produced. The carrier host takes
        // a mutable trace while its rules can still access the world.
        super::super::write_trace(game.world.ecs_mut(), self.lines);
        let mut trace = std::mem::take(&mut *game.world.ecs_mut().resource_mut::<ScriptTrace>());
        animation.performer.carrying.blocked = self.carrying.blocked;
        let mut caster = Caster {
            at: &self.at,
            tree: self.clip_tree.copied(),
            walker: &mut self.walker,
            performer: Some(&mut animation.performer),
            drawing: Some(self.entity),
        };
        let mut carrier = Carrier {
            host: Host {
                ground: self.ground,
                now,
                ms,
                install: self.install,
                talks: self.talks,
                trace: &mut trace,
                log: self.log,
                body: &mut caster,
            },
            walker_changed: &mut self.walker_changed,
        };
        run(game, &mut carrier);
        *game.world.ecs_mut().resource_mut::<ScriptTrace>() = trace;
        let blocked = animation.performer.carrying.blocked;
        if blocked != self.carrying.blocked {
            self.carrying.blocked = blocked;
            self.carrying_changed = true;
        }
        animation.apply(game.world, self.entity);
    }

    pub(super) fn attack(
        &mut self,
        game: &mut Game<'_>,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut Game<'_>, &mut dyn AttackHost),
    ) {
        self.with_carrier(game, now, ms, |game, carrier| run(game, carrier));
    }

    pub(super) fn use_ability(
        &mut self,
        game: &mut Game<'_>,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut Game<'_>, &mut dyn UseHost),
    ) {
        self.with_carrier(game, now, ms, |game, carrier| run(game, carrier));
    }
}

struct Carrier<'a, 'b> {
    host: Host<'a, 'b>,
    walker_changed: &'a mut bool,
}

macro_rules! delegate {
    ($(fn $name:ident([$($receiver:tt)*] $receiver_name:ident $(, $arg:ident: $ty:ty)*) $(-> $out:ty)?;)*) => {
        $(fn $name($($receiver)* $receiver_name $(, $arg: $ty)*) $(-> $out)? {
            $receiver_name.host.$name($($arg),*)
        })*
    };
}

impl CarrierHost for Carrier<'_, '_> {
    delegate! {
        fn now([&] self) -> f32;
        fn ms([&] self) -> f32;
        fn say([&mut] self, line: String);
        fn here([&] self) -> CoreVec3;
        fn orientation([&] self) -> CoreVec3;
        fn clip([&] self, row: i32) -> Option<f32>;
        fn overlay_stance([&mut] self, world: &mut RulesWorld, object: u32, drawn: bool);
        fn full_stance([&mut] self, world: &mut RulesWorld, object: u32, drawn: bool) -> Option<f32>;
        fn stop_left([&] self, world: &RulesWorld, object: u32) -> f32;
        fn shot_sight([&] self, ray: Option<SightRay>, target: u32) -> bool;
        fn point_sight([&] self, ray: SightRay) -> bool;
    }

    fn turn_toward(&mut self, way: CoreVec3, drawn: bool, ms: f32) {
        *self.walker_changed = true;
        self.host.turn_toward(way, drawn, ms);
    }

    fn turn_done(&mut self) {
        *self.walker_changed |= self.host.body.walker.turning.is_some();
        self.host.turn_done();
    }
}

impl UseHost for Carrier<'_, '_> {
    delegate! {
        fn plays_clips([&] self) -> bool;
        fn cast_command_seconds([&] self, world: &RulesWorld, object: u32, row: i32) -> f32;
        fn animation_length([&] self, world: &RulesWorld, object: u32, row: i32) -> f32;
    }

    fn drop_walk(&mut self) {
        *self.walker_changed = true;
        self.host.drop_walk();
    }
}

impl AttackHost for Carrier<'_, '_> {
    delegate! {
        fn stamps_soft([&] self) -> bool;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carrier_stance_leaves_main_playback_to_the_rules() {
        let mut world = RulesWorld::default();
        let pause = bevy::animation::graph::AnimationNodeIndex::new(0);
        let holder = world.ecs_mut().spawn_empty().id();
        let drawing = world
            .ecs_mut()
            .spawn((
                crate::scripting::Draws(holder),
                Performer::new(pause, Default::default()),
                AnimationPlayer::default(),
                ClipSet::default(),
            ))
            .id();
        world.ecs_mut().flush();
        world.ecs_mut().clear_trackers();

        let animation = CarrierAnimation::read(&world, drawing, holder).unwrap();
        animation.apply(&mut world, drawing);

        let ticks = world.ecs().entity(drawing);
        assert!(!ticks.get_ref::<Performer>().unwrap().is_changed());
        assert!(!ticks.get_ref::<AnimationPlayer>().unwrap().is_changed());
        assert!(!ticks.get_ref::<ClipSet>().unwrap().is_changed());
        assert!(
            !world
                .ecs()
                .entity(holder)
                .get_ref::<PlayingRows>()
                .unwrap()
                .is_changed()
        );

        let mut animation = CarrierAnimation::read(&world, drawing, holder).unwrap();
        let stance = !animation.performer.stance_wanted;
        world
            .ecs_mut()
            .get_mut::<AnimationPlayer>(drawing)
            .unwrap()
            .start(pause);
        animation.performer.stance_wanted = stance;
        world.ecs_mut().get_mut::<PlayingRows>(holder).unwrap().play(257, None);
        animation.apply(&mut world, drawing);

        let body = world.ecs().entity(drawing);
        assert_eq!(body.get::<Performer>().unwrap().stance_wanted, stance);
        assert!(body.get::<AnimationPlayer>().unwrap().animation(pause).is_some());
        assert!(!body.get_ref::<ClipSet>().unwrap().is_changed());
        assert_eq!(world.ecs().get::<PlayingRows>(holder).unwrap().current(), 257);
    }
}
