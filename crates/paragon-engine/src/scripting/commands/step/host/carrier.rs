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
use paragon_core::game::cast::use_ability::{OwnCast, UseHost};
use paragon_core::game::combat::attack::line_of_sight::SightRay;
use paragon_core::game::swing::carry_out::AttackHost;
use paragon_core::math::Vec3 as CoreVec3;

/// The animation state an attack or ability carrier reads and can change while it runs rules or scripts.
/// Only weapon overlays are edited here. Main clips all go through core's Play
/// in issue order. Writing a snapshot of PlayingRows or ClipSet back here would
/// overwrite plays issued by rules or scripts during the call.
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
        performer.upper = source.upper;
        performer.drawing = source.drawing;
        performer.dual_wield = source.dual_wield;
        world.get::<PlayingRows>(holder)?;
        world.get::<ClipSet>(drawing)?;
        world.get::<AnimationPlayer>(drawing)?;
        Some(Self { performer })
    }

    fn apply(self, world: &mut RulesWorld, drawing: Entity) {
        let world = world.ecs_mut();
        if let Some(mut performer) = world.get_mut::<Performer>(drawing) {
            if performer.upper != self.performer.upper {
                performer.upper = self.performer.upper;
            }
            if performer.drawing != self.performer.drawing {
                performer.drawing = self.performer.drawing;
            }
            if performer.stance_wanted != self.performer.stance_wanted {
                performer.stance_wanted = self.performer.stance_wanted;
            }
        }
    }
}

impl CommandBody<'_> {
    pub(super) fn sheathe(
        &self,
        world: &mut RulesWorld,
        object: u32,
        command: &paragon_core::game::commands::CommandData,
        now: f32,
    ) -> Option<f32> {
        let mut animation = CarrierAnimation::read(world, self.entity, self.holder)?;
        let seconds = crate::scripting::performer::weapons::sheathing(
            world,
            &crate::scripting::install_data::InstallData::new(self.install, self.talks),
            &mut animation.performer,
            object,
            command,
            now,
        );
        animation.apply(world, self.entity);
        seconds
    }
}

macro_rules! with_carrier {
    ($step:ident, $game:ident, $now:ident, $ms:ident, $run:ident) => {{
        let Some(mut animation) = CarrierAnimation::read($game.world, $step.entity, $step.holder) else {
            return;
        };
        // Keep command and carrier lines in the order they were produced. The carrier host takes
        // a mutable trace while its rules can still access the world.
        super::super::write_trace($game.world.ecs_mut(), $step.lines);
        let mut trace = std::mem::take(&mut *$game.world.ecs_mut().resource_mut::<ScriptTrace>());
        animation.performer.carrying.blocked = $step.carrying.blocked;
        let mut caster = Caster {
            at: &$step.at,
            tree: $step.clip_tree.copied(),
            walker: &mut $step.walker,
            performer: Some(&mut animation.performer),
            drawing: Some($step.entity),
        };
        let mut carrier = Carrier {
            host: Host {
                ground: $step.ground,
                now: $now,
                ms: $ms,
                install: $step.install,
                talks: $step.talks,
                trace: &mut trace,
                log: $step.log,
                body: &mut caster,
            },
            drawing: $step.entity,
            walker_changed: &mut $step.walker_changed,
        };
        $run($game, &mut carrier);
        *$game.world.ecs_mut().resource_mut::<ScriptTrace>() = trace;
        let blocked = animation.performer.carrying.blocked;
        if blocked != $step.carrying.blocked {
            $step.carrying.blocked = blocked;
            $step.carrying_changed = true;
        }
        animation.apply($game.world, $step.entity);
    }};
}

impl CommandBody<'_> {
    pub(super) fn attack(
        &mut self,
        game: &mut Game<'_>,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut Game<'_>, &mut dyn AttackHost),
    ) {
        with_carrier!(self, game, now, ms, run);
    }

    pub(super) fn use_ability(
        &mut self,
        game: &mut Game<'_>,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut Game<'_>, &mut dyn UseHost),
    ) {
        with_carrier!(self, game, now, ms, run);
    }
}

struct Carrier<'a, 'b> {
    host: Host<'a, 'b>,
    drawing: Entity,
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
        fn cast_events([&] self, row: i32) -> [Option<f32>; 3];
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
        fn own_cast_timing([&] self, world: &RulesWorld, object: u32, row: i32) -> Option<OwnCast>;
        fn cast_command_seconds([&] self, world: &RulesWorld, object: u32, row: i32) -> f32;
        fn animation_length([&] self, world: &RulesWorld, object: u32, row: i32) -> f32;
    }

    fn drop_walk(&mut self) {
        *self.walker_changed = true;
        self.host.drop_walk();
    }

    fn hand_back(&mut self, until: Option<(f32, i32)>) {
        *self.walker_changed = true;
        self.host.hand_back(until);
    }
}

impl AttackHost for Carrier<'_, '_> {
    delegate! {
        fn built_dual_wield([&] self) -> bool;
    }

    fn step_seconds(&self, world: &RulesWorld, object: u32, row: i32) -> f32 {
        world.ecs().get::<Performer>(self.drawing).map_or(0.0, |performer| {
            crate::scripting::performer::stepping::step_seconds(
                self.host.install,
                self.host.talks,
                world,
                object,
                performer,
                row,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carrier_overlay_leaves_main_playback_to_the_rules() {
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
        let overlay = AnimationNodeIndex::new(1);
        world
            .ecs_mut()
            .get_mut::<AnimationPlayer>(drawing)
            .unwrap()
            .start(pause);
        animation.performer.upper = Some((overlay, 1.0, 0.0));
        world.ecs_mut().get_mut::<PlayingRows>(holder).unwrap().play(257, None);
        animation.apply(&mut world, drawing);

        let body = world.ecs().entity(drawing);
        assert_eq!(body.get::<Performer>().unwrap().upper, Some((overlay, 1.0, 0.0)));
        assert!(body.get::<AnimationPlayer>().unwrap().animation(pause).is_some());
        assert!(!body.get_ref::<ClipSet>().unwrap().is_changed());
        assert_eq!(world.ecs().get::<PlayingRows>(holder).unwrap().current(), 257);
    }
}
