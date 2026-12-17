//! Answer the command rules with the creature’s body and the level scene.

mod carrier;
use super::StepClips;
use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::Walker;
use bevy::animation::graph::AnimationNodeIndex;
use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use paragon_core::ai::movement::movement_controller::MovementController;
use paragon_core::ai::pathfinding::grid::WalkGrid;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::carry_out::{self, Carrying, CommandHost};
use paragon_core::game::commands::CommandData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::World as RulesWorld;

/// What a creature's command step asks of its body and the level ([`CommandHost`]): its components for the frame, the
/// install's files and the physics scene. The rule is core's; this plays the clips, places the root motion and the
/// drawing, and asks the level's searches and rays.
pub(super) struct CommandBody<'a> {
    pub(super) holder: Entity,
    pub(super) carrying: Carrying,
    pub(super) carrying_changed: bool,
    pub(super) walker_changed: bool,
    /// The creature's place and the bearing of its orientation vector, the rules' as its step began: what its step
    /// reads of where it stands and faces.
    pub(super) at: Transform,
    pub(super) walker: Walker,
    /// Root motion for the side turn attack, queued until its carrier releases the body.
    pub(super) motions: &'a mut Vec<crate::scripting::attack::MotionAsk>,
    pub(super) entity: Entity,
    pub(super) clip_tree: Option<&'a crate::world::level::ClipTree>,
    pub(super) install: &'a paragon_assets::Index,
    pub(super) talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    pub(super) ground: Option<&'a crate::movement::ground::Ground>,
    pub(super) lines: &'a mut Vec<String>,
    /// PARAGON_SCRIPT_TRACE: the trace's lines logged too.
    pub(super) log: bool,
    pub(super) clips: &'a mut SystemState<StepClips<'static, 'static>>,
    pub(super) figure: Option<(&'a AnimationGraphHandle, &'a crate::world::level::ClipRest)>,
    /// The target of the deathblow at its queue's head, as its figure shows it.
    pub(super) blow_target: Option<TargetFigure>,
}

/// Borrow the animation components from their drawing and the rows from their holder.
type Playback<'w> = (
    Mut<'w, Performer>,
    Mut<'w, AnimationPlayer>,
    Mut<'w, ClipSet>,
    Mut<'w, PlayingRows>,
);

impl CommandBody<'_> {
    fn performer<'w>(&self, world: &'w RulesWorld) -> Option<&'w Performer> {
        world.ecs().get::<Performer>(self.entity)
    }

    fn playback<'w>(&self, world: &'w mut RulesWorld) -> Option<Playback<'w>> {
        let [drawing, holder] = world.ecs_mut().get_entity_mut([self.entity, self.holder]).ok()?;
        let (performer, player, transitions) = drawing
            .into_components_mut::<(&mut Performer, &mut AnimationPlayer, &mut ClipSet)>()
            .ok()?;
        let rows = holder.into_mut::<PlayingRows>()?;
        Some((performer, player, transitions, rows))
    }
}

/// A deathblow's target as its figure shows it when the attacker's turn begins: its apr_base row and the animation it
/// plays.
#[derive(Clone, Copy)]
pub(super) struct TargetFigure {
    pub(super) object: u32,
    pub(super) look: Option<i32>,
    pub(super) playing: i32,
}

impl CommandHost<AnimationNodeIndex> for CommandBody<'_> {
    fn parts(&self) -> (&Carrying, &MovementController<AnimationNodeIndex>) {
        (&self.carrying, &self.walker.controller)
    }

    fn carrying_mut(&mut self) -> &mut Carrying {
        self.carrying_changed = true;
        &mut self.carrying
    }

    fn controller_mut(&mut self) -> &mut MovementController<AnimationNodeIndex> {
        self.walker_changed = true;
        &mut self.walker.controller
    }

    fn here(&self) -> CoreVec3 {
        self.at.translation.core()
    }

    fn forward(&self) -> CoreVec3 {
        (self.at.rotation * Vec3::Y).core()
    }

    fn posed(&self, world: &RulesWorld) -> bool {
        self.performer(world).is_some_and(|performer| performer.pose.is_some())
    }

    fn strafes(&self) -> bool {
        self.walker.strafe.is_some()
    }

    fn combat_speed(&self, world: &RulesWorld) -> bool {
        self.performer(world)
            .is_some_and(crate::scripting::performer::Performer::in_combat)
    }

    fn has_clip(&self, world: &RulesWorld, row: i32) -> bool {
        self.performer(world)
            .and_then(|p| crate::scripting::performer::stepping::node_file(self.install, p, row))
            .is_some()
    }

    fn fly_clip(&self, world: &RulesWorld, row: i32) -> Option<carry_out::FlyClip> {
        crate::scripting::performer::stepping::fly_clip(self.install, self.performer(world)?, row)
    }

    fn step_seconds(&self, world: &RulesWorld, object: u32, row: i32) -> f32 {
        self.performer(world).map_or(0.0, |performer| {
            crate::scripting::performer::stepping::step_seconds(self.install, self.talks, world, object, performer, row)
        })
    }

    fn clip_seconds(&self, world: &RulesWorld, row: i32) -> Option<f32> {
        let performer = self.performer(world)?;
        let node = |r| crate::scripting::performer::stepping::node_file(self.install, performer, r);
        crate::scripting::performer::stepping::own_clip_seconds(self.install, &node, row)
    }

    fn playing_row(&self, world: &RulesWorld) -> i32 {
        world
            .ecs()
            .get::<PlayingRows>(self.holder)
            .map_or(0, PlayingRows::current)
    }

    fn stop_left(&self, world: &RulesWorld, object: u32) -> f32 {
        crate::scripting::approach::stop_left(
            self.install,
            world,
            object,
            self.clip_tree.copied(),
            &self.walker,
            self.performer(world),
        )
    }

    fn use_spot(
        &self,
        grid: &WalkGrid,
        world: &paragon_core::world::World,
        target: u32,
        user: CoreVec3,
        personal_space: f32,
        eye: f32,
        retry: bool,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<paragon_core::math::Vec2> {
        crate::world::doors::use_spot(
            self.install,
            grid,
            world,
            target,
            self.ground,
            user.glam(),
            personal_space,
            eye,
            retry,
            probe,
        )
        .map(ToCore::core)
    }

    fn sees(&self, ray: Option<paragon_core::game::combat::attack::line_of_sight::SightRay>, target: u32) -> bool {
        crate::scripting::attack::shot_sight(self.ground, ray, target)
    }

    fn views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        self.ground.is_none_or(|g| g.views(world, a, b))
    }

    fn begin_move(&mut self, world: &mut RulesWorld) {
        if self.walker.motion != paragon_core::ai::movement::Motion::Moving || self.walker.anim.held().is_some() {
            return;
        }
        if let Some((performer, mut player, mut transitions, mut rows)) = self.playback(world)
            && let Some((cycle, _)) = performer.cycle(self.walker.running)
            && transitions.main() != Some(cycle)
        {
            performer.begin_move(&self.walker, &mut player, &mut transitions, &mut rows);
        }
    }

    fn set_weapon_state(&mut self, world: &mut RulesWorld, object: u32, mode: i32, now: f32) {
        crate::scripting::performer::combat_moves::drive_weapon_state(world.ecs_mut(), self.entity, object, mode, now);
    }

    fn let_clip_run_out(&mut self, world: &mut RulesWorld, row: Option<i32>) {
        if let Some((performer, player, mut transitions, rows)) = self.playback(world)
            && transitions
                .main()
                .and_then(|main| player.animation(main))
                .is_some_and(|animation| animation.repeat_mode() == bevy::animation::RepeatAnimation::Never)
        {
            crate::scripting::performer::stepping::let_clip_run_out(
                &performer,
                &mut transitions,
                &player,
                rows.trees(),
                &InstallData::new(self.install, None),
                row.unwrap_or_else(|| rows.current()),
            );
        }
    }

    fn fetch_clips(&mut self, world: &mut RulesWorld, row: i32) {
        /// The most rows of a chain made ready: a clip and what it hands on to, as far as the effects' `load_chain`
        /// walks.
        const CHAIN_ROWS: usize = 6;
        let (Some((graph, rest)), Some(tree)) = (self.figure, self.clip_tree) else {
            return;
        };
        let Ok(StepClips {
            mut graphs,
            clips,
            mut performers,
        }) = self.clips.get_mut(world.ecs_mut())
        else {
            return;
        };
        let Ok(mut performer) = performers.get_mut(self.entity) else {
            return;
        };
        let crate::audio::creature_sound::NamedClips {
            mut assets,
            mut names,
            mut cache,
        } = clips;
        let mut make = |file: &str, clip: &paragon_assets::Clip| {
            crate::creature::anim::figure_clip_in(
                &mut assets,
                &mut names,
                &mut cache,
                self.install,
                file,
                clip,
                &rest.0,
                rest.1,
                crate::creature::anim::Marks::Raised,
            )
        };
        let data = InstallData::new(self.install, None);
        let mut at = row;
        for _ in 0..CHAIN_ROWS {
            crate::scripting::performer::clips::load_row_with(
                self.install,
                &mut graphs,
                &mut make,
                graph,
                *tree,
                &mut performer,
                at,
            );
            at = paragon_core::game::performing::row_transition(&data, at);
            if at <= 0 {
                break;
            }
        }
    }

    fn deathblow_figures(&self, world: &RulesWorld, target: u32) -> carry_out::DeathblowFigures {
        let seen = self.blow_target.filter(|figure| figure.object == target);
        carry_out::DeathblowFigures {
            // The gore option taken as on (the game's default; its byte, 0x00838210, is not identified).
            gore: true,
            built_wield: self.performer(world).map_or(0, |performer| performer.wield),
            attacker_look: self.clip_tree.map(|tree| tree.appearance),
            target_look: seen.and_then(|figure| figure.look),
            target_playing: seen.map(|figure| figure.playing),
        }
    }

    fn random(&mut self, world: &mut RulesWorld) -> u32 {
        world
            .ecs_mut()
            .get_mut::<Performer>(self.entity)
            .map_or(0, |mut performer| performer.random())
    }

    fn sheathing(&mut self, world: &mut RulesWorld, object: u32, command: &CommandData, now: f32) -> Option<f32> {
        self.sheathe(world, object, command, now)
    }

    fn end_commands(&mut self, world: &mut RulesWorld, object: u32) {
        if !world.command_ends(object).is_empty() {
            self.walker_changed = true;
            crate::movement::command_end::apply_ends_of(world, object, &mut self.walker);
        }
    }

    fn attacking(
        &mut self,
        game: &mut paragon_core::game::Game<'_>,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(
            &mut paragon_core::game::Game<'_>,
            &mut dyn paragon_core::game::swing::carry_out::AttackHost,
        ),
    ) {
        self.attack(game, now, ms, run);
    }

    fn using(
        &mut self,
        game: &mut paragon_core::game::Game<'_>,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut paragon_core::game::Game<'_>, &mut dyn paragon_core::game::cast::use_ability::UseHost),
    ) {
        self.use_ability(game, now, ms, run);
    }

    fn say(&mut self, line: String) {
        self.lines.push(line);
    }

    fn log(&mut self, line: &str) {
        if self.log {
            info!("{line}");
        }
    }

    fn info(&mut self, line: &str) {
        info!("{line}");
    }

    fn debug(&mut self, line: &str) {
        debug!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body<'a>(
        world: &mut RulesWorld,
        install: &'a paragon_assets::Index,
        performer: Performer,
        motions: &'a mut Vec<crate::scripting::attack::MotionAsk>,
        lines: &'a mut Vec<String>,
        clips: &'a mut SystemState<StepClips<'static, 'static>>,
    ) -> CommandBody<'a> {
        CommandBody {
            holder: world.entity_of(world.hero()).unwrap(),
            entity: world.ecs_mut().spawn(performer).id(),
            walker: default(),
            at: default(),
            clip_tree: None,
            install,
            clips,
            motions,
            lines,
            carrying: default(),
            carrying_changed: false,
            walker_changed: false,
            talks: None,
            ground: None,
            log: false,
            figure: None,
            blow_target: None,
        }
    }

    #[test]
    fn the_first_high_dragon_turn_uses_its_directional_node_and_both_flight_marks() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut world = RulesWorld::default();
        let mut performer = Performer::new(AnimationNodeIndex::new(0), default());
        let mut trees = paragon_core::animation::trees::TreeSet::default();
        trees.add("c_highdraga_exp");
        performer.clips.follow(&trees, |_, _| None);
        assert!(!performer.clips.contains_key(&288));
        let mut clips = SystemState::new(world.ecs_mut());
        let (mut motions, mut lines) = (Vec::new(), Vec::new());
        let host = body(&mut world, &install, performer, &mut motions, &mut lines, &mut clips);
        let flight = carry_out::fly(
            0.5,
            90.0,
            0.0,
            1.0,
            false,
            true,
            &|row| host.has_clip(&world, row),
            &|row| host.fly_clip(&world, row),
        );
        let marks = host.fly_clip(&world, 288).unwrap();
        // c_highdrag.tn90r.evt from anims.erf.
        assert_eq!((marks.collision_ms, marks.impact_ms), (530, 1330));
        assert_eq!(
            flight,
            carry_out::Fly::Play {
                clip: 288,
                facing: 90.0,
                fraction: 1330.0 / marks.length_ms as f32,
                no_collision: false,
            }
        );
    }

    #[test]
    fn a_command_measures_the_drawn_stop_even_if_the_world_appearance_changed() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut world = RulesWorld::default();
        let object = world.hero();
        world.model_state_mut(object).unwrap().appearance = -1;
        let node = AnimationNodeIndex::new(1);
        let performer = Performer::new(AnimationNodeIndex::new(0), [(74, (node, 2.267))].into_iter().collect());
        let mut clips = SystemState::new(world.ecs_mut());
        let (mut motions, mut lines) = (Vec::new(), Vec::new());
        let mut host = body(&mut world, &install, performer, &mut motions, &mut lines, &mut clips);
        host.walker.speed = 3.0;
        host.walker.anim.on_anim_event(
            paragon_core::animation::clip_events::ClipEventKind::MovementSetTransition,
            "",
            |row| row == 0,
            |_| 74,
        );
        assert_eq!(host.stop_left(&world, object), 0.0);
        host.clip_tree = Some(&crate::world::level::ClipTree {
            appearance: 1,
            gender: 1,
        });
        let travel = host.stop_left(&world, object);
        assert!((travel - 0.0958).abs() < 0.005, "{travel}");
    }
}
