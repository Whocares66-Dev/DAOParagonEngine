//! Answer the command rules with the creature’s body and the level scene.

mod carrier;
use super::StepClips;
use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::{BLEND, MOVE_BLEND, Performer};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::Walker;
use bevy::animation::graph::AnimationNodeIndex;
use bevy::ecs::system::SystemState;
use bevy::ecs::world::CommandQueue;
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
    /// What the step queues of the app's world, applied once the rules let it go.
    pub(super) commands: &'a mut CommandQueue,
    pub(super) entity: Entity,
    pub(super) clip_tree: Option<&'a crate::world::level::ClipTree>,
    pub(super) install: &'a paragon_assets::Index,
    pub(super) talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    pub(super) ground: Option<&'a crate::movement::ground::Ground>,
    pub(super) focus: Option<paragon_core::math::Vec3>,
    pub(super) lines: &'a mut Vec<String>,
    /// PARAGON_SCRIPT_TRACE: the trace's lines logged too.
    pub(super) log: bool,
    pub(super) clips: &'a mut SystemState<StepClips<'static, 'static>>,
    pub(super) figure: Option<(&'a AnimationGraphHandle, &'a crate::world::level::ClipRest)>,
    /// The target of the deathblow at its queue's head, as its figure shows it.
    pub(super) blow_target: Option<TargetFigure>,
    /// What the step asks of another creature's body, done once the turn's own components are let go: an interaction's
    /// clip on its partner.
    pub(super) motions: &'a mut Vec<crate::scripting::attack::MotionAsk>,
    /// The projectiles' sounds of the frame (an attack's shot), written once the creatures are done.
    pub(super) shots: &'a mut Vec<crate::audio::creature_sound::ProjectileSound>,
    /// The projectiles the uses launched, heard once the turn's components are let go.
    pub(super) launched: &'a mut Vec<(u32, paragon_core::game::cast::use_ability::Launched)>,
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
            .is_some_and(|performer| performer.clips.contains_key(&row))
    }

    fn fly_clip(&self, world: &RulesWorld, row: i32) -> Option<carry_out::FlyClip> {
        fly_clip(self.install, self.clip_tree, self.performer(world)?, row)
    }

    fn step_seconds(&self, world: &RulesWorld, object: u32, row: i32) -> f32 {
        self.performer(world).map_or(0.0, |performer| {
            crate::scripting::performer::stepping::step_seconds(self.install, self.talks, world, object, performer, row)
        })
    }

    fn clip_seconds(&self, world: &RulesWorld, row: i32) -> Option<f32> {
        crate::scripting::performer::stepping::own_clip_seconds(self.install, self.performer(world)?, row)
    }

    fn played_clip_seconds(&self, world: &RulesWorld, row: i32) -> Option<f32> {
        self.performer(world)?.clips.get(&row).map(|&(_, seconds)| seconds)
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
            None,
            &self.walker,
            self.performer(world),
            world.ecs().get::<AnimationPlayer>(self.entity),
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
        let ground = crate::movement::ground::walk_scene();
        crate::world::doors::use_spot(
            self.install,
            grid,
            world,
            target,
            ground.as_ref(),
            user.glam(),
            personal_space,
            eye,
            retry,
            probe,
        )
        .map(ToCore::core)
    }

    fn jump_spot(
        &self,
        grid: &WalkGrid,
        at: CoreVec3,
        reach: f32,
        reachable: bool,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<CoreVec3> {
        crate::movement::walk::safe_location::safe_spot(grid, at.to_array(), reach, reachable, None, probe)
            .map(CoreVec3::from_array)
    }

    fn row_root_clip(
        &self,
        world: &paragon_core::world::World,
        row: i32,
    ) -> Option<paragon_core::ai::movement::root_motion::Clip> {
        // The row's clip as the creature plays it (its own tree, or one lent), kept where its `.gad` holds a gob track
        // (field 4008, `AnimClip::HasGobAnim` 0x00A38F20), as an effect's clip is (`effects::start_motion`).
        let performer = world.ecs().get::<Performer>(self.entity)?;
        let (file, _) = crate::scripting::performer::clips::row_file(self.install, *self.clip_tree?, performer, row)?;
        crate::creature::root_motion::gad(self.install, &file)
            .filter(|g| g.has_gob_anim())
            .map(crate::creature::root_motion::record_clip)
    }

    fn sees(&self, ray: Option<paragon_core::game::combat::attack::line_of_sight::SightRay>, target: u32) -> bool {
        let ground = crate::movement::ground::walk_scene();
        crate::scripting::attack::shot_sight(ground.as_ref(), ray, target)
    }

    fn views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        self.ground.is_none_or(|g| g.views(world, a, b))
    }

    fn play_pause(&mut self, world: &mut RulesWorld) {
        if let Some((performer, mut player, mut transitions, mut rows)) = self.playback(world) {
            transitions
                .play(&mut rows, &mut player, PAUSE_ROW, performer.pause, BLEND)
                .repeat();
        }
    }

    fn enter_idle(&mut self, world: &mut RulesWorld) {
        if let Some((performer, mut player, mut transitions, mut rows)) = self.playback(world)
            && paragon_core::ai::movement::transition::enter_idle(rows.current()).is_some()
            && let Some(pause) = transitions.enter_idle(&mut rows, &mut player, performer.pause, MOVE_BLEND)
        {
            pause.repeat();
        }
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

    fn play_looping(&mut self, world: &mut RulesWorld, row: i32) {
        if let Some((performer, mut player, mut transitions, mut rows)) = self.playback(world)
            && let Some(&(node, _)) = performer.clips.get(&row)
        {
            transitions.play(&mut rows, &mut player, row, node, BLEND).repeat();
        }
    }

    fn play_row(
        &mut self,
        world: &mut RulesWorld,
        row: i32,
        blend: paragon_core::game::commands::animation::Blend,
        looping: bool,
    ) {
        if let Some((mut performer, mut player, mut transitions, mut rows)) = self.playback(world)
            && performer.clip(row).is_some()
        {
            let stance = performer.stance_wanted;
            crate::scripting::performer::stepping::play_row(
                performer.bypass_change_detection(),
                &mut transitions,
                &mut rows,
                &mut player,
                row,
                blend,
                looping,
            );
            if stance != performer.stance_wanted {
                performer.set_changed();
            }
        }
    }

    fn clip_placed(
        &mut self,
        world: &RulesWorld,
        row: i32,
        seconds: f32,
        placement: paragon_core::game::sync::Placement,
    ) {
        if let (Some(tree), Some(performer)) = (self.clip_tree, world.ecs().get::<Performer>(self.entity)) {
            self.commands.push(crate::scripting::performer::effects::start_motion(
                self.entity,
                self.install,
                tree,
                performer,
                row,
                seconds,
                self.at.translation,
                self.walker.orientation,
                Some(placement),
            ));
        }
    }

    fn play_on_partner(
        &mut self,
        partner: u32,
        row: i32,
        blend: paragon_core::game::commands::animation::Blend,
        looping: bool,
        placement: Option<paragon_core::game::sync::Placement>,
    ) {
        self.motions.push(crate::scripting::attack::MotionAsk::PartnerClip {
            object: partner,
            row,
            blend,
            looping,
            placement,
        });
    }

    fn fetch_clips(&mut self, world: &mut RulesWorld, row: i32) {
        /// The most rows of a chain made ready: a clip and what it hands on to, as far as core's `death_chain_lengths`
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

    fn controller_off_at(&mut self, at: f32) {
        let entity = self.entity;
        self.commands.push(move |world: &mut World| {
            if let Ok(mut drawing) = world.get_entity_mut(entity) {
                drawing.insert(crate::scripting::death::ControllerOffAt(at));
            }
        });
    }

    fn end_commands(&mut self, world: &mut RulesWorld, object: u32) {
        if !world.command_ends(object).is_empty() {
            self.walker_changed = true;
            crate::movement::command_end::apply_ends_of(world, object, &mut self.walker);
        }
    }

    fn pause_at_end(&mut self, world: &mut RulesWorld) {
        self.walker_changed = true;
        if let Some((mut performer, mut player, mut transitions, mut rows)) = self.playback(world) {
            crate::scripting::attack::Body {
                performer: performer.bypass_change_detection(),
                player: &mut player,
                transitions: &mut transitions,
                rows: &mut rows,
                walker: &mut self.walker,
            }
            .stand_blended(crate::scripting::attack::PAUSE_ROW);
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

    fn launched(&mut self, projectile: u32, launched: &paragon_core::game::cast::use_ability::Launched) {
        self.launched.push((projectile, launched.clone()));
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

/// A flight clip's events as `CSSubActionHandler::Fly` (0x007A2B60) reads them: the creature's node for the row
/// (`AnimBase::FindNodeByAnimationId`), none where it has none; its first event 0x23 (collision off) and 0x24 (impact)
/// in milliseconds, -1 for none (`AnimBase::ClipEventsEntry::GetEventTimeMs` 0x00A38780, CALLs at 0x007A2F7A and
/// 0x007A2F9D), and its length (`CCCreature::AnimationLength`).
fn fly_clip(
    install: &paragon_assets::Index,
    clip_tree: Option<&crate::world::level::ClipTree>,
    performer: &Performer,
    row: i32,
) -> Option<carry_out::FlyClip> {
    /// `GetEventTimeMs`'s answer for a clip with no such event.
    const NO_EVENT: i32 = -1;
    /// `OnAnimationEvent`'s case 0x23 (0x006C0BF0): the controller turned off.
    const COLLISION_OFF_EVENT: u32 = 0x23;
    /// The flight's impact, whose share of the clip ends the placement's ease (0x007A2F9D).
    const IMPACT_EVENT: u32 = 0x24;
    let &(_, seconds) = performer.clips.get(&row)?;
    let file = clip_tree
        .and_then(|tree| crate::scripting::performer::clips::row_file(install, *tree, performer, row).map(|(f, _)| f));
    let event = |id: u32| {
        file.as_deref()
            .and_then(|f| crate::scripting::performer::clips::clip_event_ms(install, f, id))
            .unwrap_or(NO_EVENT)
    };
    Some(carry_out::FlyClip {
        collision_ms: event(COLLISION_OFF_EVENT),
        impact_ms: event(IMPACT_EVENT),
        length_ms: (seconds * paragon_core::ai::ai_slice::MS_PER_SECOND) as i32,
    })
}
