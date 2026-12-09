//! Connect ability and attack rules to the caster and the scene.

use super::{
    Caster,
    timing::{animation_seconds_of, cast_command_seconds_of, own_cast_timing},
};
use crate::creature::clipset::{Next, PAUSE_ROW};
use crate::scripting::ScriptTrace;
use crate::scripting::approach::ranged_goal_in;
use crate::scripting::attack::shot_sight;
use crate::scripting::performer::{BLEND, MOVE_BLEND, TRANSITION_BLEND};
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::ai::move_update::{MoveCx, Walk, walk};
use paragon_core::game::approach::Approach;
use paragon_core::game::carrier::{Blend, CarrierHost};
use paragon_core::game::cast::use_ability::{OwnCast, UseHost};
use paragon_core::math::{Vec2 as CoreVec2, Vec3 as CoreVec3};
use paragon_core::world::World;

/// What core's carriers ask of their host ([`CarrierHost`]), answered by the frame and the creature's own components;
/// `own` is what one carrier's own questions need beside (nothing for a use's [`UseHost`], the frame's arrows, sounds
/// and root motions for an attack's, scripting/attack.rs).
pub(in crate::scripting) struct Host<'a, 'b, X> {
    pub(in crate::scripting) ground: Option<&'a crate::movement::ground::Ground>,
    pub(in crate::scripting) focus: Option<CoreVec3>,
    pub(in crate::scripting) now: f32,
    pub(in crate::scripting) ms: f32,
    pub(in crate::scripting) install: &'a paragon_assets::Index,
    pub(in crate::scripting) talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    pub(in crate::scripting) trace: &'a mut ScriptTrace,
    pub(in crate::scripting) log: bool,
    pub(in crate::scripting) body: &'a mut Caster<'b>,
    pub(in crate::scripting) own: X,
}

impl<X> CarrierHost for Host<'_, '_, X> {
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
        self.body.cast_events(row)
    }

    fn play(&mut self, row: i32, repeat: bool, blend: Blend) {
        if let Some((node, _)) = self.body.clip(row) {
            let blend = match blend {
                Blend::Usual => BLEND,
                Blend::Transition => TRANSITION_BLEND,
            };
            self.body.play_with(row, node, repeat, blend);
        }
    }

    fn overlay_stance(&mut self, world: &mut World, object: u32, drawn: bool) {
        self.body.overlay_stance(world, object, drawn, self.now);
    }

    fn full_stance(&mut self, world: &mut World, object: u32, drawn: bool) -> Option<f32> {
        self.body.full_stance(world, object, drawn, self.now)
    }

    fn drop_path(&mut self) {
        self.body.walker.path.clear();
        self.body.walker.next = 0;
    }

    fn stop_left(&self, world: &World, object: u32) -> f32 {
        crate::scripting::approach::stop_left(
            self.install,
            world,
            object,
            self.body.tree,
            &*self.body.walker,
            self.body.performer.as_deref(),
            self.body.player.as_deref(),
        )
    }

    fn walk(
        &mut self,
        game: &mut paragon_core::game::Game<'_>,
        approach: &mut Approach,
        object: u32,
        goal: CoreVec2,
        look_ahead: bool,
        stop_left: f32,
        runs: bool,
    ) -> Option<i32> {
        let now = self.now;
        let body = &mut *self.body;
        let here = body.at.translation;
        let ground = self.ground;
        let mut unblocked = paragon_core::ai::in_way::Blocked::Clear;
        let area = crate::scripting::route::Area::new();
        let scene = area.scene();
        let strafes = body.walker.strafe.is_some();
        let cx = MoveCx {
            object,
            ms: self.ms,
            here: here.truncate().core(),
            z: here.z,
            game,
            ctx: crate::scripting::route::Area::context(&scene, self.focus),
            walker: &mut body.walker.controller,
            strafes,
            blocked: body
                .performer
                .as_deref_mut()
                .map_or(&mut unblocked, |p| &mut p.carrying.blocked),
            view: &|w, a, b| ground.is_none_or(|g| g.views(w, a, b)),
            look_ahead,
            stop_left,
        };
        let walk = walk(approach, cx, goal, runs);
        // PARAGON_SCRIPT_TRACE: each update of the approach's move update (0x007A9130), for a frame-exact comparison
        // with the game's (#375): the frame's ms, the search's calls so far (RequestPath 0x0073EA80 answering 4), the
        // path the walker holds after the step, and the speed and place the update began with.
        let (update, blocked) = if self.log {
            let search = approach.search.map_or(0, |(_, calls)| calls);
            let update = format!(
                "{now:.3} s: object {object} approach update: dt {:.1} ms, search calls {search}, path {} next {}, speed {:.2}, at {:.3}, {:.3}",
                self.ms,
                body.walker.path.len(),
                body.walker.next,
                body.walker.speed,
                here.x,
                here.y,
            );
            let blocked = approach
                .blocked_seen
                .take()
                .map(|blocked| format!("{now:.2} s: object {object} approach blocked: {blocked:?}"));
            (Some(update), blocked)
        } else {
            (None, None)
        };
        let mut started_line = None;
        let status = match walk {
            Walk::Ended(status) => Some(status),
            Walk::Going(Some(started)) => {
                if started.fresh {
                    started_line = Some(format!(
                        "{now:.2} s: object {object} {} its approach ({} points, flag 1 {runs}, speeds {:.2}/{:.2})",
                        if started.running { "runs" } else { "walks" },
                        started.points,
                        body.walker.walk_speed,
                        body.walker.run_speed,
                    ));
                }
                if started.first
                    && let Some((walk, rate)) = body.performer.as_ref().and_then(|p| p.cycle(started.running))
                    && let (Some(player), Some(transitions), Some(rows)) = (
                        body.player.as_deref_mut(),
                        body.transitions.as_deref_mut(),
                        body.rows.as_deref_mut(),
                    )
                {
                    transitions
                        .play_movement(rows, player, walk, MOVE_BLEND)
                        .repeat()
                        .set_speed(rate);
                }
                None
            }
            Walk::Going(None) => None,
        };
        for line in [update, blocked, started_line].into_iter().flatten() {
            self.say(line);
        }
        status
    }

    fn turn_toward(&mut self, way: CoreVec3, drawn: bool, ms: f32) {
        self.body.walker.turning = Some(way);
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

    fn ranged_goal(
        &mut self,
        f: &mut paragon_core::scripting::commands::Functions<'_>,
        object: u32,
        here: CoreVec2,
        place: CoreVec3,
        most: f32,
        least: f32,
    ) -> CoreVec2 {
        ranged_goal_in(f, object, here.glam(), place.glam(), most, least).core()
    }
}

impl UseHost for Host<'_, '_, ()> {
    fn plays_clips(&self) -> bool {
        self.body.performer.is_some()
    }

    fn play_at_speed(&mut self, row: i32, speed: f32) {
        let body = &mut self.body;
        if let (Some((node, _)), Some(player), Some(transitions), Some(rows)) = (
            body.clip(row),
            body.player.as_deref_mut(),
            body.transitions.as_deref_mut(),
            body.rows.as_deref_mut(),
        ) {
            transitions.play(rows, player, row, node, BLEND).set_speed(speed);
        }
    }

    fn then_once(&mut self, row: i32) {
        if let Some((node, _)) = self.body.clip(row) {
            self.body.then(Next::once(node, row));
        }
    }

    fn stand(&mut self) {
        self.body.stand();
    }

    fn drop_walk(&mut self) {
        self.body.walker.drop_walk();
    }

    fn hand_back(&mut self, finished: bool, until: Option<(f32, i32)>) {
        let body = &mut *self.body;
        let stop_if_undriven = |walker: &mut crate::world::level::Walker| {
            if walker.driven {
                walker.path.clear();
                walker.next = 0;
            } else {
                walker.drop_walk();
            }
        };
        let end_clip = until.and_then(|(_, row)| body.clip(row)).map(|(node, _)| node);
        if let (Some(clip), Some(performer)) = (end_clip, body.performer.as_deref_mut()) {
            stop_if_undriven(body.walker);
            // The end clip hands back to the pause when it is done (0x00696C50), unless another clip has taken
            // over.
            if let Some(clips) = body.transitions.as_deref_mut()
                && clips.main() == Some(clip)
            {
                clips.then(Next::looping(performer.pause, PAUSE_ROW));
            }
        } else {
            // A use that did not end in success has its pause played (the creature's slot 0xB0 with row 1, CALL at
            // 0x00746D07), which `stand` is; its form package's release after it (0x00706EB0) is the resource
            // manager's, replaced (ledger). A use that ended in success with no end clip (a talent with no end row)
            // lets its cast clip play on to its own end, where Done hands to the pause (0x00696C50), rather than
            // cutting it at four fifths.
            let playing = finished
                && body.performer.is_some()
                && match (body.player.as_deref(), body.transitions.as_deref()) {
                    (Some(player), Some(clips)) => clips.main().and_then(|m| player.animation(m)).is_some_and(|a| {
                        a.repeat_mode() == bevy::animation::RepeatAnimation::Never && !a.is_finished()
                    }),
                    _ => false,
                };
            if playing {
                stop_if_undriven(body.walker);
                let pause = body.performer.as_ref().map_or_else(|| unreachable!(), |p| p.pause);
                body.then(Next::looping(pause, PAUSE_ROW));
            } else {
                body.stand();
            }
        }
    }

    fn own_cast_timing(&self, world: &World, object: u32, row: i32) -> Option<OwnCast> {
        let trees = self.body.performer.as_ref().map(|p| p.clips.trees());
        own_cast_timing(self.install, self.talks, world, object, row, self.body.tree, trees)
    }

    fn cast_command_seconds(&self, world: &World, object: u32, row: i32) -> f32 {
        let loaded = |r: i32| self.body.clip(r).map(|(_, length)| length);
        let trees = self.body.performer.as_ref().map(|p| p.clips.trees());
        let (install, talks, tree) = (self.install, self.talks, self.body.tree);
        cast_command_seconds_of(
            install,
            talks,
            world,
            object,
            row,
            self.body.loaded(&loaded),
            tree,
            trees,
        )
    }

    fn animation_length(&self, world: &World, object: u32, row: i32) -> f32 {
        let loaded = |r: i32| self.body.clip(r).map(|(_, length)| length);
        let trees = self.body.performer.as_ref().map(|p| p.clips.trees());
        let (install, talks, tree) = (self.install, self.talks, self.body.tree);
        animation_seconds_of(
            install,
            talks,
            world,
            object,
            row,
            self.body.loaded(&loaded),
            tree,
            trees,
        )
    }
}
