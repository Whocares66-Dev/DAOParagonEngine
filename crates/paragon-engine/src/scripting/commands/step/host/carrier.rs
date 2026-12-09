//! Adapt the carrier callbacks that need the rules world and mutable body state at once.

use super::{CommandBody, RulesWorld};
use crate::creature::clipset::ClipSet;
use crate::scripting::ScriptTrace;
use crate::scripting::abilities::{Caster, Host};
use crate::scripting::attack::Shown;
use crate::scripting::performer::Performer;
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::Game;
use paragon_core::game::approach::Approach;
use paragon_core::game::carrier::{Blend, CarrierHost};
use paragon_core::game::cast::use_ability::{OwnCast, UseHost};
use paragon_core::game::combat::attack::line_of_sight::SightRay;
use paragon_core::game::swing::carry_out::AttackHost;
use paragon_core::math::{Vec2 as CoreVec2, Vec3 as CoreVec3};

/// The animation state an attack or ability carrier reads and can change while it runs rules or scripts.
/// The drawing remains readable in Bevy during the call. Only the carrier's edits are applied afterward.
struct CarrierAnimation {
    performer: Performer,
    player: AnimationPlayer,
    transitions: ClipSet,
    rows: PlayingRows,
    began_plays: u32,
    next_changed: bool,
}

impl CarrierAnimation {
    fn read(world: &RulesWorld, drawing: Entity, holder: Entity) -> Option<Self> {
        let world = world.ecs();
        let source = world.get::<Performer>(drawing)?;
        let mut performer = Performer::new(source.pause, Default::default());
        performer.clips.clone_from(&source.clips);
        performer.kinds.clone_from(&source.kinds);
        performer.cast_events.clone_from(&source.cast_events);
        performer.walk = source.walk;
        performer.run = source.run;
        performer.stance_wanted = source.stance_wanted;
        performer.upper = source.upper;
        performer.drawing = source.drawing;
        performer.dual_wield = source.dual_wield;
        let rows = world.get::<PlayingRows>(holder)?.clone();
        Some(Self {
            performer,
            player: world.get::<AnimationPlayer>(drawing)?.clone(),
            transitions: world.get::<ClipSet>(drawing)?.clone(),
            began_plays: rows.plays(),
            rows,
            next_changed: false,
        })
    }

    fn apply(self, world: &mut RulesWorld, drawing: Entity, holder: Entity) {
        let world = world.ecs_mut();
        let mut overlay_changed = false;
        if let Some(mut performer) = world.get_mut::<Performer>(drawing) {
            overlay_changed = performer.upper != self.performer.upper;
            if overlay_changed {
                performer.upper = self.performer.upper;
            }
            if performer.drawing != self.performer.drawing {
                performer.drawing = self.performer.drawing;
            }
            if performer.stance_wanted != self.performer.stance_wanted {
                performer.stance_wanted = self.performer.stance_wanted;
            }
        }
        let played = self.began_plays != self.rows.plays();
        if played && let Some(mut rows) = world.get_mut::<PlayingRows>(holder) {
            *rows = self.rows;
        }
        // A repeated overlay can reset the player's weight without changing the overlay record.
        let overlay_weight_changed = self.performer.upper.is_some_and(|(node, ..)| {
            let weight = |animation: &bevy::animation::ActiveAnimation| animation.weight().to_bits();
            let before = world
                .get::<AnimationPlayer>(drawing)
                .and_then(|player| player.animation(node))
                .map(weight);
            let after = self.player.animation(node).map(weight);
            before != after
        });
        if (played || overlay_changed || overlay_weight_changed)
            && let Some(mut player) = world.get_mut::<AnimationPlayer>(drawing)
        {
            *player = self.player;
        }
        if (played || self.next_changed)
            && let Some(mut transitions) = world.get_mut::<ClipSet>(drawing)
        {
            *transitions = self.transitions;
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
            &mut animation.performer,
            &mut animation.player,
            &mut animation.transitions,
            &mut animation.rows,
            object,
            command,
            now,
        );
        animation.apply(world, self.entity, self.holder);
        seconds
    }
}

macro_rules! with_carrier {
    ($step:ident, $game:ident, $now:ident, $ms:ident, $own:expr, $run:ident) => {{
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
            player: Some(&mut animation.player),
            transitions: Some(&mut animation.transitions),
            rows: Some(&mut animation.rows),
        };
        let mut carrier = Carrier {
            host: Host {
                ground: $step.ground,
                focus: $step.focus,
                now: $now,
                ms: $ms,
                install: $step.install,
                talks: $step.talks,
                trace: &mut trace,
                log: $step.log,
                body: &mut caster,
                own: $own,
            },
            drawing: $step.entity,
            walker_changed: &mut $step.walker_changed,
            next_changed: &mut animation.next_changed,
        };
        $run($game, &mut carrier);
        *$game.world.ecs_mut().resource_mut::<ScriptTrace>() = trace;
        let blocked = animation.performer.carrying.blocked;
        if blocked != $step.carrying.blocked {
            $step.carrying.blocked = blocked;
            $step.carrying_changed = true;
        }
        animation.apply($game.world, $step.entity, $step.holder);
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
        with_carrier!(
            self,
            game,
            now,
            ms,
            Shown {
                shots: self.shots,
                motions: self.motions
            },
            run
        );
    }

    pub(super) fn use_ability(
        &mut self,
        game: &mut Game<'_>,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut Game<'_>, &mut dyn UseHost),
    ) {
        with_carrier!(self, game, now, ms, (), run);
    }
}

struct Carrier<'a, 'b, X> {
    host: Host<'a, 'b, X>,
    drawing: Entity,
    walker_changed: &'a mut bool,
    next_changed: &'a mut bool,
}

macro_rules! delegate {
    ($(fn $name:ident([$($receiver:tt)*] $receiver_name:ident $(, $arg:ident: $ty:ty)*) $(-> $out:ty)?;)*) => {
        $(fn $name($($receiver)* $receiver_name $(, $arg: $ty)*) $(-> $out)? {
            $receiver_name.host.$name($($arg),*)
        })*
    };
}

impl<X> CarrierHost for Carrier<'_, '_, X> {
    delegate! {
        fn now([&] self) -> f32;
        fn ms([&] self) -> f32;
        fn say([&mut] self, line: String);
        fn here([&] self) -> CoreVec3;
        fn orientation([&] self) -> CoreVec3;
        fn clip([&] self, row: i32) -> Option<f32>;
        fn cast_events([&] self, row: i32) -> [Option<f32>; 3];
        fn play([&mut] self, row: i32, repeat: bool, blend: Blend);
        fn overlay_stance([&mut] self, world: &mut RulesWorld, object: u32, drawn: bool);
        fn full_stance([&mut] self, world: &mut RulesWorld, object: u32, drawn: bool) -> Option<f32>;
        fn stop_left([&] self, world: &RulesWorld, object: u32) -> f32;
        fn shot_sight([&] self, ray: Option<SightRay>, target: u32) -> bool;
        fn point_sight([&] self, ray: SightRay) -> bool;
        fn ranged_goal([&mut] self, f: &mut paragon_core::scripting::commands::Functions<'_>, object: u32, here: CoreVec2, place: CoreVec3, most: f32, least: f32) -> CoreVec2;
    }

    fn drop_path(&mut self) {
        *self.walker_changed |= !self.host.body.walker.path.is_empty() || self.host.body.walker.next != 0;
        self.host.drop_path();
    }

    fn walk(
        &mut self,
        game: &mut Game<'_>,
        approach: &mut Approach,
        object: u32,
        goal: CoreVec2,
        look_ahead: bool,
        stop_left: f32,
        runs: bool,
    ) -> Option<i32> {
        *self.walker_changed = true;
        self.host
            .walk(game, approach, object, goal, look_ahead, stop_left, runs)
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

impl UseHost for Carrier<'_, '_, ()> {
    delegate! {
        fn plays_clips([&] self) -> bool;
        fn play_at_speed([&mut] self, row: i32, speed: f32);
        fn own_cast_timing([&] self, world: &RulesWorld, object: u32, row: i32) -> Option<OwnCast>;
        fn cast_command_seconds([&] self, world: &RulesWorld, object: u32, row: i32) -> f32;
        fn animation_length([&] self, world: &RulesWorld, object: u32, row: i32) -> f32;
    }

    fn then_once(&mut self, row: i32) {
        *self.next_changed |= self.host.body.clip(row).is_some();
        self.host.then_once(row);
    }

    fn stand(&mut self) {
        *self.walker_changed = true;
        self.host.stand();
    }

    fn drop_walk(&mut self) {
        *self.walker_changed = true;
        self.host.drop_walk();
    }

    fn hand_back(&mut self, finished: bool, until: Option<(f32, i32)>) {
        *self.walker_changed = true;
        *self.next_changed = true;
        self.host.hand_back(finished, until);
    }
}

impl AttackHost for Carrier<'_, '_, Shown<'_>> {
    delegate! {
        fn play_at([&mut] self, row: i32, speed: f32, fade: Option<f32>);
        fn play_pause([&mut] self);
        fn built_dual_wield([&] self) -> bool;
        fn placed([&mut] self, object: u32, row: i32, seconds: f32, placement: paragon_core::game::sync::Placement);
        fn arrow_launched([&mut] self, shooter: u32, target: u32, row: i32, from: CoreVec3, to: CoreVec3, seconds: f32);
    }

    fn stop_movement(&mut self) {
        *self.walker_changed = true;
        self.host.stop_movement();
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
    fn carrier_animation_marks_playback_changes_only_when_it_plays() {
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
        animation.apply(&mut world, drawing, holder);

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
        animation
            .transitions
            .play(
                &mut animation.rows,
                &mut animation.player,
                crate::creature::clipset::PAUSE_ROW,
                pause,
                crate::scripting::performer::BLEND,
            )
            .repeat();
        animation.apply(&mut world, drawing, holder);

        let body = world.ecs().entity(drawing);
        assert!(!body.get_ref::<Performer>().unwrap().is_changed());
        let player = body.get_ref::<AnimationPlayer>().unwrap();
        assert!(player.is_changed());
        assert_eq!(
            player.animation(pause).unwrap().repeat_mode(),
            bevy::animation::RepeatAnimation::Forever
        );
        let transitions = body.get_ref::<ClipSet>().unwrap();
        assert!(transitions.is_changed());
        assert_eq!(transitions.main(), Some(pause));
        let rows = world.ecs().entity(holder).get_ref::<PlayingRows>().unwrap();
        assert!(rows.is_changed());
        assert_eq!(rows.plays(), 1);
    }
}
