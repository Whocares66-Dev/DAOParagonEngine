use super::adapter::{plain_actors, step_times};
use super::sampling::{GadKeys, sample, stage_pose};
use crate::conversation::cutscene::stage::{StageView, camera_tag};
use crate::conversation::cutscene::{Acted, Playing};
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::conversation::cutscene::step;
use paragon_core::math::{Quat as CoreQuat, Vec3 as CoreVec3};
use paragon_formats::cutscene::{Cutscene, Kind};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;

/// Storage reused across substeps and frames. Binding and clip preparation can change the inputs between steps.
#[derive(Default)]
pub(in super::super) struct StepBuffers {
    heights: Vec<f32>,
    overlays: Vec<HashSet<usize>>,
    has_look_at: Vec<bool>,
    mapped: Vec<bool>,
    transition_clip: Vec<Option<f32>>,
    bound_at: Vec<Option<(CoreVec3, CoreQuat)>>,
    gad: GadKeys,
    positions: StepPositions,
}

#[derive(Default)]
pub(in super::super) struct StepPositions {
    before: Vec<CoreVec3>,
    current: Vec<Option<CoreVec3>>,
}

/// The host's answers to the step (core's `cutscene::step::Host`): the file's own samplers through the shim, the stage
/// file and the physics ground.
pub(in super::super) struct StepHost<'a> {
    pub(super) name: &'a str,
    pub(super) cut: &'a Cutscene,
    pub(super) stage: (Vec3, Quat),
    pub(super) stage_file: Option<&'a paragon_formats::stage::Stage>,
    pub(super) henchman: Option<usize>,
    pub(super) heights: &'a [f32],
    /// The actors in the player's list order ([`Playing::step_order`]).
    pub(super) order: &'a [usize],
    pub(super) ground: Option<crate::movement::ground::Ground>,
    /// Each actor's animation actions whose clip is an overlay.
    pub(super) overlays: &'a [HashSet<usize>],
    /// The world's random streams for the step, whose CRT stream a shake's noise reseeds and draws as it is made
    /// ([`crate::conversation::shake::tables`]); the caller takes them from the world and gives them back after.
    pub(super) gad: RefCell<GadKeys>,
    pub(super) random: &'a Cell<paragon_core::random::Randoms>,
}

impl step::Host for StepHost<'_> {
    fn value(&self, actor: usize, action: usize, curve: usize, time: f32) -> f32 {
        sample(&self.cut.actors[actor].actions[action], curve, time)
    }

    fn travel_at(
        &self,
        actor: usize,
        action: usize,
        time: f32,
    ) -> (Option<paragon_core::math::Vec3>, Option<CoreQuat>) {
        let (position, orientation) = self
            .gad
            .borrow_mut()
            .sample(&self.cut.actors[actor].actions[action], time);
        (
            position.map(paragon_core::math::Vec3::from_array),
            orientation.map(CoreQuat::from_array),
        )
    }

    fn travel_last_keys(&self, actor: usize, action: usize) -> (Option<paragon_core::math::Vec3>, Option<CoreQuat>) {
        // The last whole key of each list, its values after its time (a part key at the end is none, as the exe counts
        // the keys, `ApplyGadStep` 0x007D92E0).
        let Kind::PlayAnimation(animation) = &self.cut.actors[actor].actions[action].kind else {
            return (None, None);
        };
        (
            animation
                .gad_positions
                .last()
                .map(|k| paragon_core::math::Vec3::from_array(k.position)),
            animation
                .gad_orientations
                .last()
                .map(|k| CoreQuat::from_array(k.orientation)),
        )
    }

    fn shake_tables(&self, actor: usize, action: usize) -> Vec<Vec<f32>> {
        let mut random = self.random.get();
        let tables = crate::conversation::shake::tables(&self.cut.actors[actor].actions[action], &mut random);
        self.random.set(random);
        tables
    }

    fn trace_ground_height(&self, place: paragon_core::math::Vec3, range: f32) -> Option<f32> {
        self.ground
            .as_ref()
            .and_then(|ground| ground.trace_ground_height(place.to_array(), range))
    }

    fn has_stage_file(&self) -> bool {
        self.stage_file.is_some()
    }

    fn stage_place(&self, tag: &str) -> Option<(paragon_core::math::Vec3, CoreQuat)> {
        let place = self.stage_file?.place(tag)?;
        Some((
            paragon_core::math::Vec3::from_array(place.position),
            CoreQuat::from_array(place.orientation),
        ))
    }

    /// A stage camera (0x007DF2F0): the .stg's camera `camera_tag` names, placed by the stage's transform, its field of
    /// view through the cut's divide by the aspect, as a camera track's; never aimed at its LookingAt, only lifted or
    /// pitched by it (`StageView::look_at`).
    fn stage_camera(&self, actor: usize, action: usize) -> Option<step::JumpPose> {
        let x = &self.cut.actors[actor].actions[action];
        let Kind::JumpToCamera(jump) = &x.kind else {
            return None;
        };
        let tag = self.stage_file.map(|f| camera_tag(jump, f, self.cut, self.henchman));
        let found = self.stage_file.zip(tag.as_deref()).and_then(|(f, t)| f.camera(t));
        let Some(camera) = found else {
            debug!("cut {}: no stage camera for {} ({:?})", self.name, jump.tag, tag);
            return None;
        };
        let view = StageView {
            stage: self.stage,
            file: self.stage_file,
            cut: self.cut,
            order: self.order,
            heights: self.heights,
            ground: self.ground.as_ref(),
        };
        let (position, orientation) = stage_pose(self.stage, camera.position, camera.orientation);
        let (position, orientation) = view.place_stage_camera(camera, x.start, position, orientation);
        debug!("cut {}: stage camera {} (placed at {position})", self.name, camera.tag);
        Some(step::JumpPose {
            position: position.core(),
            orientation: orientation.core(),
            fov: Some(camera.fov),
        })
    }

    fn clip_is_overlay(&self, actor: usize, action: usize) -> bool {
        self.overlays[actor].contains(&action)
    }
}

impl Playing {
    /// The step (`0x007DD4C0`): every action's start and stop in [the time before, t] and t itself, each time in turn,
    /// each actor advanced through it (`Actor::Advance` 0x007DA1E0); then what the whole of it shows: the camera, and
    /// the frame effects live at t. An actor's state carries from one step to the next: its place and turn are what the
    /// actions last set. At its end each actor's room is found again where it has none or the step moved it
    /// (0x007DD770, core's `step::step_update_room`); a figure of the cut's own is lit by that room
    /// (`render::lights::HeldRoom`, set in `update`).
    ///
    /// Left:
    /// - The time since the time before that `Step` hands `Advance` with each time (`*it - previous`, 0x007DD673, the
    ///   first previous being the clock's time less the step's own `dt`, 0x007DD5D2): core's `step::advance` takes
    ///   none, and what reads it is `Advance`'s (0x007DA481).
    /// - `SoundManager::FlushListenerPosition` (0x005B6440) and `SoundManager::Update(5, dt)` (0x005BD880) in cutscene
    ///   mode (0x007DD739): the host's mixer places its listener from the cut's camera and updates every frame
    ///   (audio/mixer.rs `place_listener`).
    /// - The room of an actor that drives an area's creature: its model's room is also its creature's own
    ///   (`CCObject::UpdateRoom` 0x00695D70), which the host works out from the creature's place (`Ground::room_of`);
    ///   the cut's is kept in the actor's state and not put over it.
    ///
    /// `play_all` is `Step`'s flag (0x007DD4C0's second argument, `playAll`): set for a frame's step, clear for a
    /// jump's (`seek_marker`) and the cut's first, which leave out the actions that skip when seeking
    /// ([`paragon_core::conversation::cutscene::actor::skips_when_seeking`]). `dt` is `Step`'s seconds (the clock's
    /// step): the window starts at `t - dt` (0x007DA0F0, 0x007DA145..0x007DA154).
    pub(super) fn step_to(
        &mut self,
        t: f32,
        before: f32,
        play_all: bool,
        random: &Cell<paragon_core::random::Randoms>,
    ) -> Vec<f32> {
        self.stepped = t;
        // The step's own time is among them (0x007DA0F0's final rule).
        let times = step_times(&self.cut, &self.actors, before, t);
        let mut player = step::PlayerState {
            camera_id: self.camera_id,
            fog: self.fog_action,
            offset: self.offset.core(),
        };
        self.with_step_ctx(random, |ctx, host, actors, positions| {
            // `Step` keeps where each actor stands before its times (+0xD0, 0x007DD59D), for the room pass at its end.
            positions.before.clear();
            positions.current.clear();
            for (a, acted) in actors.iter().enumerate() {
                positions.before.push(step::get_position(ctx, a, &acted.state));
                positions.current.push(acted.position);
            }
            // `Step` clears each actor's applied-look flag before its times (0x007DD4C0, the store of +0x162 at the
            // head of the function).
            for acted in actors.iter_mut() {
                acted.realign.step();
            }
            // Each time, the actors in the player's sorted list (`Step` 0x007DD4C0 over +0x1CC, sorted at 0x007E3F45):
            // the later one's camera, subtitle and fog stand.
            for &time in &times {
                for &a in host.order {
                    step::advance(
                        ctx,
                        a,
                        time,
                        play_all,
                        &positions.current,
                        &mut actors[a].state,
                        &mut player,
                    );
                    // Later actors see this actor's new position, including within the same substep.
                    positions.current[a] = actors[a].position;
                }
            }
            // The room pass (0x007DD770): each actor's room found again where it has none or the step moved it.
            for &a in host.order {
                let drawn = actors[a].entity.is_some();
                let room_at = |at: paragon_core::math::Vec3| host.ground.as_ref().map(|g| g.room_at(at.to_array()));
                step::step_update_room(ctx, a, positions.before[a], drawn, room_at, &mut actors[a].state);
            }
        });
        self.camera_id = player.camera_id;
        self.fog_action = player.fog;
        self.offset = player.offset.glam();
        self.derive(t);
        times
    }

    /// `f` over the cut as core's step reads it (`step::Ctx`, over the app's [`StepHost`]: the stage, its file, the
    /// ground, the actors' heights and clips, the world's random streams `random`) and the actors' state, which it may
    /// change: the step's and the bind's.
    pub(in super::super) fn with_step_ctx<R>(
        &mut self,
        random: &Cell<paragon_core::random::Randoms>,
        f: impl FnOnce(&step::Ctx, &StepHost, &mut [Acted], &mut StepPositions) -> R,
    ) -> R {
        let stage = self.stage();
        let plain = self.plain.get_or_insert_with(|| plain_actors(&self.cut, &self.actors));
        let buffers = &mut self.step_buffers;
        buffers.heights.clear();
        buffers.has_look_at.clear();
        buffers.mapped.clear();
        buffers.transition_clip.clear();
        buffers.bound_at.clear();
        buffers.overlays.resize_with(self.actors.len(), HashSet::new);
        for (actor, overlays) in self.actors.iter().zip(&mut buffers.overlays) {
            buffers
                .heights
                .push(paragon_core::conversation::cutscene::actor::get_height(actor.height));
            buffers.has_look_at.push(actor.entity.is_some());
            buffers.mapped.push(actor.object.is_some() && !actor.figure);
            // UpdateFollowerAniHack asks the model's graph for the transition clip's length. A missing clip uses 0.
            buffers.transition_clip.push(
                (actor.state.pose.transition && actor.on_graph).then(|| actor.transition.map_or(0.0, |c| c.length)),
            );
            buffers
                .bound_at
                .push(actor.bound_at.map(|b| (b.translation.core(), b.rotation.core())));
            overlays.clear();
            overlays.extend(
                actor
                    .clips
                    .iter()
                    .filter(|(_, clip)| clip.overlay())
                    .map(|(&action, _)| action),
            );
        }
        let host = StepHost {
            name: &self.name,
            cut: &self.cut,
            stage,
            stage_file: self.stage_file.as_ref(),
            henchman: self.henchman,
            heights: &buffers.heights,
            order: &self.step_order,
            ground: crate::movement::ground::walk_scene(),
            overlays: &buffers.overlays,
            gad: RefCell::new(std::mem::take(&mut buffers.gad)),
            random,
        };
        let grid = crate::movement::walk::current();
        let ctx = step::Ctx {
            actors: plain,
            stage: self.player.stage(),
            henchman: self.henchman,
            auto_lift: self.auto_lift.unwrap_or(0.0),
            conversation: self.line.is_some(),
            incoming: self.incoming.core(),
            fps: self.player.clock().fps(),
            grid: grid.as_deref(),
            light_occlusion: self.cut.light_occlusion,
            has_look_at: &buffers.has_look_at,
            mapped: &buffers.mapped,
            transition_clip: &buffers.transition_clip,
            bound_at: &buffers.bound_at,
            host: &host,
        };
        let result = f(&ctx, &host, &mut self.actors, &mut buffers.positions);
        buffers.gad = host.gad.into_inner();
        result
    }
    /// A step to `t` as a normal frame makes it (tests).
    #[cfg(test)]
    pub(in super::super) fn run_to(&mut self, t: f32) {
        let random = std::cell::Cell::new(paragon_core::random::Randoms::default());
        self.step_to(t, t - (t - self.stepped), true, &random);
    }
}
