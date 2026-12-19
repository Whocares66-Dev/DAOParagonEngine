//! Adapt the carrier callbacks that need the rules world and mutable body state at once.

use super::{CommandBody, RulesWorld};
use crate::scripting::ScriptTrace;
use crate::scripting::abilities::{Caster, Host};
use paragon_core::game::Game;
use paragon_core::game::carrier::CarrierHost;
use paragon_core::game::cast::use_ability::UseHost;
use paragon_core::game::combat::attack::line_of_sight::SightRay;
use paragon_core::game::data_arrays::DataArrays;
use paragon_core::game::swing::carry_out::AttackHost;
use paragon_core::math::Vec3 as CoreVec3;

impl CommandBody<'_> {
    pub(super) fn sheathe(&self, world: &mut RulesWorld, object: u32, request: &DataArrays) -> Option<f32> {
        let data = crate::scripting::install_data::InstallData::new(self.install, self.talks);
        if let Some(entity) = self.entity {
            return crate::scripting::performer::weapons::sheathing(world, &data, object, request, entity);
        }
        // `CSSubActionHandler::DrawOrSheathe` (0x007A26E0) without a model (`HasAnimation` false): switches
        // `WeaponsDrawn` immediately and returns no clip duration.
        let (was, combat_state) = world.creature(object).map_or(
            (false, paragon_core::game::combat::combat_data::CombatState::Out),
            |o| (o.combat.weapons_drawn(), o.combat.state()),
        );
        if paragon_core::game::performing::stance_skipped(request, combat_state) {
            return None;
        }
        let drawn = paragon_core::game::performing::sheathing_drawn(request, was);
        paragon_core::game::performing::play_stance(world, &data, object, drawn, None, |_, _| false);
        None
    }

    fn with_carrier(
        &mut self,
        game: &mut Game<'_>,
        now: f32,
        ms: f32,
        run: impl FnOnce(&mut Game<'_>, &mut Carrier<'_, '_>),
    ) {
        // Keep command and carrier lines in the order they were produced. The carrier host takes
        // a mutable trace while its rules can still access the world.
        super::super::write_trace(game.world.ecs_mut(), self.lines);
        let mut trace = game
            .world
            .ecs_mut()
            .get_resource_mut::<ScriptTrace>()
            .map_or_else(Default::default, |mut t| std::mem::take(&mut *t));
        let mut caster = Caster {
            at: &self.at,
            tree: self.clip_tree.copied(),
            walker: &mut self.walker,
            drawing: self.entity,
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
        if let Some(mut slot) = game.world.ecs_mut().get_resource_mut::<ScriptTrace>() {
            *slot = trace;
        }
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
        fn clip([&] self, world: &RulesWorld, row: i32) -> Option<f32>;
        fn animation_length([&] self, world: &RulesWorld, object: u32, row: i32) -> f32;
        fn overlay_stance([&mut] self, world: &mut RulesWorld, object: u32, drawn: bool);
        fn full_stance([&mut] self, world: &mut RulesWorld, object: u32, drawn: bool) -> Option<f32>;
        fn stop_left([&] self, world: &RulesWorld, object: u32) -> f32;
        fn shot_sight([&] self, ray: Option<SightRay>, target: u32) -> bool;
        fn point_sight([&] self, ray: SightRay) -> bool;
    }

    fn turn_toward(&mut self, game: &Game<'_>, object: u32, way: CoreVec3, drawn: bool, ms: f32) {
        *self.walker_changed = true;
        self.host.turn_toward(game, object, way, drawn, ms);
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

    use crate::creature::clipset::ClipSet;
    use crate::scripting::performer::Performer;
    use bevy::prelude::*;
    use paragon_core::animation::playing::PlayingRows;

    #[test]
    fn carrier_stance_leaves_main_playback_to_the_rules() {
        let install = paragon_assets::Index::build(&std::env::temp_dir().join("empty-body"), None, None).unwrap();
        let mut world = RulesWorld::default();
        world.ecs_mut().init_resource::<ScriptTrace>();
        let object = world.hero();
        let holder = world.entity_of(object).unwrap();
        let pause = bevy::animation::graph::AnimationNodeIndex::new(0);
        let drawing = world
            .ecs_mut()
            .spawn((
                crate::scripting::Draws(holder),
                Performer::new(pause, default()),
                AnimationPlayer::default(),
                ClipSet::default(),
            ))
            .id();
        world.ecs_mut().flush();
        world.ecs_mut().clear_trackers();
        let mut body = CommandBody {
            holder,
            entity: Some(drawing),
            at: default(),
            walker: default(),
            clip_tree: None,
            install: &install,
            lines: &mut Vec::new(),
            carrying: default(),
            carrying_changed: false,
            walker_changed: false,
            talks: None,
            ground: None,
            log: false,
            blow_target: None,
            show_gore: true,
        };
        body.with_carrier(&mut Game::bare(&mut world), 0.0, 0.0, |game, carrier| {
            let world = &mut *game.world;
            assert_eq!(carrier.clip(world, 257), None);
            assert!(!world.ecs().entity(drawing).get_ref::<Performer>().unwrap().is_changed());

            // Rules can start a new main clip while the carrier has control.
            world
                .ecs_mut()
                .get_mut::<Performer>(drawing)
                .unwrap()
                .clips
                .insert(257, (pause, 1.25));
            world
                .ecs_mut()
                .get_mut::<AnimationPlayer>(drawing)
                .unwrap()
                .start(pause);
            world.ecs_mut().get_mut::<PlayingRows>(holder).unwrap().play(257, None);
            carrier.overlay_stance(world, object, true);
            assert_eq!(carrier.clip(world, 257), Some(1.25));
        });
        let drawing = world.ecs().entity(drawing);
        assert!(drawing.get::<Performer>().unwrap().stance_wanted);
        assert!(drawing.get::<AnimationPlayer>().unwrap().animation(pause).is_some());
        assert_eq!(world.ecs().get::<PlayingRows>(holder).unwrap().current(), 257);
    }
}
