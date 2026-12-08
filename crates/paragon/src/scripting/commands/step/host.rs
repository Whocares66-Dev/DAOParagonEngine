//! Answer the command rules with the creature’s body and the level scene.

use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use crate::scripting::ScriptTrace;
use crate::scripting::attack::Body;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::{BLEND, MOVE_BLEND, Performer, weapons::sheathing};
use crate::vector::{ToCore, ToGlam};
use bevy::animation::graph::AnimationNodeIndex;
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use paragon_core::ai::movement::movement_controller::MovementController;
use paragon_core::ai::pathfinding::grid::WalkGrid;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::carry_out::{self, Carrying, CommandHost};
use paragon_core::game::commands::CommandData;
use paragon_core::math::Vec3 as CoreVec3;

/// What a creature's command step asks of its body and the level ([`CommandHost`]): its components for the frame, the
/// install's files and the physics scene. The rule is core's; this plays the clips, places the root motion and the
/// drawing, and asks the level's searches and rays.
pub(super) struct CommandBody<'a> {
    pub(super) performer: &'a mut Performer,
    pub(super) player: &'a mut AnimationPlayer,
    pub(super) transitions: &'a mut ClipSet,
    /// The rows its plays record (core's `PlayingRows`, held out of its object with the clip set).
    pub(super) rows: &'a mut PlayingRows,
    /// The creature's place and the bearing of its orientation vector, the rules' as its step began: what its step
    /// reads of where it stands and faces.
    pub(super) at: &'a mut Transform,
    pub(super) walker: &'a mut crate::world::level::Walker,
    /// What the step queues of the app's world, applied once the rules let it go.
    pub(super) commands: &'a mut CommandQueue,
    pub(super) entity: Entity,
    pub(super) clip_tree: Option<&'a crate::world::level::ClipTree>,
    pub(super) install: &'a paragon_assets::Index,
    pub(super) talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    pub(super) ground: Option<&'a crate::movement::ground::Ground>,
    pub(super) focus: Option<paragon_core::math::Vec3>,
    pub(super) trace: &'a mut ScriptTrace,
    /// PARAGON_SCRIPT_TRACE: the trace's lines logged too.
    pub(super) log: bool,
    /// What a clip not fetched with the creature's is made with ([`CommandHost::fetch_clips`]): the animation graphs,
    /// the maker of a file's clip for the figure's rest and scale, and the figure's own graph, where it has one and a
    /// rest pose.
    pub(super) graphs: &'a mut Assets<AnimationGraph>,
    pub(super) make_clip: &'a mut dyn FnMut(&str, &paragon_assets::Clip) -> Handle<AnimationClip>,
    pub(super) figure: Option<&'a AnimationGraphHandle>,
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

/// The carriers' shared host (abilities.rs's `Host`) over a creature's components as the command step's host holds
/// them, `own` what one carrier's own questions need beside, handed to `run`.
macro_rules! carrier_host {
    ($body:ident, $now:expr, $ms:expr, $own:expr, $run:expr) => {{
        let own = $own;
        let mut caster = crate::scripting::abilities::Caster {
            at: &$body.at,
            tree: $body.clip_tree.copied(),
            walker: &mut *$body.walker,
            performer: Some(&mut *$body.performer),
            player: Some(&mut *$body.player),
            transitions: Some(&mut *$body.transitions),
            rows: Some(&mut *$body.rows),
        };
        let mut host = crate::scripting::abilities::Host {
            ground: $body.ground,
            focus: $body.focus,
            now: $now,
            ms: $ms,
            install: $body.install,
            talks: $body.talks,
            trace: &mut *$body.trace,
            log: $body.log,
            body: &mut caster,
            own,
        };
        ($run)(&mut host);
    }};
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
    fn parts(&mut self) -> (&mut Carrying, &mut MovementController<AnimationNodeIndex>) {
        (&mut self.performer.carrying, &mut self.walker.controller)
    }

    fn here(&self) -> CoreVec3 {
        self.at.translation.core()
    }

    fn forward(&self) -> CoreVec3 {
        (self.at.rotation * Vec3::Y).core()
    }

    fn posed(&self) -> bool {
        self.performer.pose.is_some()
    }

    fn strafes(&self) -> bool {
        self.walker.strafe.is_some()
    }

    fn has_clip(&self, row: i32) -> bool {
        self.performer.clips.contains_key(&row)
    }

    fn fly_clip(&self, row: i32) -> Option<carry_out::FlyClip> {
        fly_clip(self.install, self.clip_tree, &*self.performer, row)
    }

    fn step_seconds(&self, world: &paragon_core::world::World, object: u32, row: i32) -> f32 {
        crate::scripting::performer::stepping::step_seconds(
            self.install,
            self.talks,
            world,
            object,
            &*self.performer,
            row,
        )
    }

    fn clip_seconds(&self, row: i32) -> Option<f32> {
        crate::scripting::performer::stepping::own_clip_seconds(self.install, &*self.performer, row)
    }

    fn played_clip_seconds(&self, row: i32) -> Option<f32> {
        self.performer.clips.get(&row).map(|&(_, seconds)| seconds)
    }

    fn playing_row(&self) -> i32 {
        self.rows.current()
    }

    fn stop_left(&self, world: &paragon_core::world::World, object: u32) -> f32 {
        crate::scripting::approach::stop_left(
            self.install,
            world,
            object,
            None,
            &*self.walker,
            Some(&*self.performer),
            Some(&*self.player),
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

    fn sees(&self, ray: Option<paragon_core::game::combat::attack::line_of_sight::SightRay>, target: u32) -> bool {
        let ground = crate::movement::ground::walk_scene();
        crate::scripting::attack::shot_sight(ground.as_ref(), ray, target)
    }

    fn views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        self.ground.is_none_or(|g| g.views(world, a, b))
    }

    fn play_pause(&mut self) {
        let pause = self.performer.pause;
        self.transitions
            .play(self.rows, self.player, PAUSE_ROW, pause, BLEND)
            .repeat();
    }

    fn enter_idle(&mut self) {
        // `EnterIdle` 0x00A6ABF0: the pause over the movement tree (0x00A6AC81).
        if let Some(pause) = self
            .transitions
            .enter_idle(self.rows, self.player, self.performer.pause, MOVE_BLEND)
        {
            pause.repeat();
        }
    }

    fn begin_move(&mut self) {
        self.performer
            .begin_move(self.walker, self.player, self.transitions, self.rows);
    }

    fn set_weapon_state(&mut self, world: &mut paragon_core::world::World, object: u32, mode: i32, now: f32) {
        crate::scripting::performer::weapons::set_weapon_state(world, self.performer, self.player, object, mode, now);
    }

    fn let_clip_run_out(&mut self, row: Option<i32>) {
        let row = row.unwrap_or_else(|| self.rows.current()); // 0x006956B8
        crate::scripting::performer::stepping::let_clip_run_out(
            &*self.performer,
            &mut *self.transitions,
            &*self.player,
            self.rows.trees(),
            &InstallData::new(self.install, None),
            row,
        );
    }

    fn play_looping(&mut self, row: i32) {
        if let Some(&(node, _)) = self.performer.clips.get(&row) {
            self.transitions.play(self.rows, self.player, row, node, BLEND).repeat();
        }
    }

    fn play_row(&mut self, row: i32, blend: paragon_core::game::commands::animation::Blend, looping: bool) {
        crate::scripting::performer::stepping::play_row(
            self.performer,
            self.transitions,
            self.rows,
            self.player,
            row,
            blend,
            looping,
        );
    }

    fn clip_placed(&mut self, row: i32, seconds: f32, placement: paragon_core::game::sync::Placement) {
        // Only a clip with a gob track moves the creature.
        if let Some(tree) = self.clip_tree {
            self.commands.push(crate::scripting::performer::effects::start_motion(
                self.entity,
                self.install,
                tree,
                &*self.performer,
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

    fn fetch_clips(&mut self, row: i32) {
        /// The most rows of a chain made ready: a clip and what it hands on to, as far as core's `death_chain_lengths`
        /// walks.
        const CHAIN_ROWS: usize = 6;
        let (Some(graph), Some(tree)) = (self.figure, self.clip_tree) else {
            return;
        };
        let data = InstallData::new(self.install, None);
        let mut at = row;
        for _ in 0..CHAIN_ROWS {
            crate::scripting::performer::clips::load_row_with(
                self.install,
                self.graphs,
                self.make_clip,
                graph,
                *tree,
                self.performer,
                at,
            );
            at = paragon_core::game::performing::row_transition(&data, at);
            if at <= 0 {
                break;
            }
        }
    }

    fn deathblow_figures(&self, target: u32) -> carry_out::DeathblowFigures {
        let seen = self.blow_target.filter(|figure| figure.object == target);
        carry_out::DeathblowFigures {
            // The gore option taken as on (the game's default; its byte, 0x00838210, is not identified).
            gore: true,
            built_wield: self.performer.wield,
            attacker_look: self.clip_tree.map(|tree| tree.appearance),
            target_look: seen.and_then(|figure| figure.look),
            target_playing: seen.map(|figure| figure.playing),
        }
    }

    fn random(&mut self) -> u32 {
        self.performer.random()
    }

    fn sheathing(
        &mut self,
        world: &mut paragon_core::world::World,
        object: u32,
        command: &CommandData,
        now: f32,
    ) -> Option<f32> {
        sheathing(
            world,
            self.performer,
            self.player,
            self.transitions,
            self.rows,
            object,
            command,
            now,
        )
    }

    fn controller_off_at(&mut self, at: f32) {
        let entity = self.entity;
        self.commands.push(move |world: &mut World| {
            if let Ok(mut drawing) = world.get_entity_mut(entity) {
                drawing.insert(crate::scripting::death::ControllerOffAt(at));
            }
        });
    }

    fn end_commands(&mut self, world: &mut paragon_core::world::World, object: u32) {
        crate::movement::command_end::apply_ends_of(world, object, self.walker);
    }

    fn pause_at_end(&mut self) {
        Body {
            performer: &mut *self.performer,
            player: &mut *self.player,
            transitions: &mut *self.transitions,
            rows: &mut *self.rows,
            walker: &mut *self.walker,
        }
        .stand_blended(crate::scripting::attack::PAUSE_ROW);
    }

    fn attacking(
        &mut self,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut dyn paragon_core::game::swing::carry_out::AttackHost),
    ) {
        let own = crate::scripting::attack::Shown {
            shots: &mut *self.shots,
            motions: &mut *self.motions,
        };
        carrier_host!(self, now, ms, own, |host: &mut crate::scripting::abilities::Host<
            '_,
            '_,
            crate::scripting::attack::Shown<'_>,
        >| run(host));
    }

    fn using(
        &mut self,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut dyn paragon_core::game::cast::use_ability::UseHost),
    ) {
        carrier_host!(self, now, ms, (), |host: &mut crate::scripting::abilities::Host<
            '_,
            '_,
            (),
        >| run(host));
    }

    fn launched(&mut self, projectile: u32, launched: &paragon_core::game::cast::use_ability::Launched) {
        self.launched.push((projectile, launched.clone()));
    }

    fn say(&mut self, line: String) {
        self.trace.push(line);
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
