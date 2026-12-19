use super::sampling::{quat, value_at};
use crate::conversation::cutscene::{Acted, LineKey, Playing, SKIP_MARKER};
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::conversation::cutscene::cutscene_player::{CutHeader, CutscenePlayer, Holder, PlayerUpdate};
use paragon_core::conversation::cutscene::{self as rules, step};
use paragon_formats::cutscene::{Cutscene, Kind};

impl Playing {
    /// The stage every actor's place goes through, as the player holds it.
    pub(in super::super) fn stage(&self) -> (Vec3, Quat) {
        let (at, turn) = self.player.stage();
        (at.glam(), turn.glam())
    }

    /// A cut loaded to play: its player made and started (`CutscenePlayer::CutscenePlayer` 0x007E26E0, `Load`
    /// 0x007E1910, `Start` 0x007CD0D0: the host binds its actors in the same frame, before any update), its actors as
    /// the player lists them. `stage_at_speaker` is a line's `ConversationStageAtCurrentLocation`.
    pub(in super::super) fn new(name: String, cut: Cutscene, stage: (Vec3, Quat), line: Option<LineKey>) -> Self {
        Self::of_line(name, cut, stage, line, false)
    }

    pub(in super::super) fn of_line(
        name: String,
        mut cut: Cutscene,
        stage: (Vec3, Quat),
        line: Option<LineKey>,
        stage_at_speaker: bool,
    ) -> Self {
        // `CutscenePlayer::AddActor` (0x007E0D20): an actor of id -1 is dropped at once.
        cut.actors
            .retain(|a| paragon_core::conversation::cutscene::actor_list::actor_kept(a.id as i32));
        // An actor's list holds only what `CreateAction` (0x007DDAA0) makes (core's `keep_created_actions`); the
        // henchman list is taken so as it is added (core's `apply_henchman_actions`).
        for actor in &mut cut.actors {
            paragon_core::conversation::cutscene::actor_list::keep_created_actions(&mut actor.actions, |x| {
                x.kind.number()
            });
        }
        // Each action as `CreateAction` (0x007DDAA0) makes it: a spoken line's stop is its constructor's (0x007DC0D0),
        // and so is a face's (0x007DD1B0).
        for x in cut
            .actors
            .iter_mut()
            .flat_map(|a| &mut a.actions)
            .chain(&mut cut.henchman_actions)
        {
            x.stop = rules::actions::made_stop(x.kind.number(), x.stop);
        }
        // A skip marker's constructor puts its start among the player's where it is before the run time (0x007DCC60):
        // the player keeps or drops each (`cutscene_player::keeps_skip_marker`).
        let markers: Vec<f32> = cut
            .actors
            .iter()
            .flat_map(|a| a.actions.iter())
            .filter(|x| x.kind.number() == SKIP_MARKER)
            .map(|x| x.start)
            .collect();
        let holder = if line.is_some() {
            Holder::Line { stage_at_speaker }
        } else {
            Holder::Script
        };
        let header = CutHeader {
            fps: cut.fps,
            run_time: cut.run_time,
            end_script: cut.end_script.clone(),
            animatic: cut.movie.clone(),
            play_until_voice: cut.play_until_vo_completes,
            shadow_radius: cut.shadow_radius,
            enable_level_fbes: cut.enable_level_fbes,
        };
        let mut player = CutscenePlayer::new(name.clone(), header, holder, (stage.0.core(), stage.1.core()), markers);
        player.start();
        // The pose machinery as the constructor reads it (`EC::Cutscene::Actor::Actor` 0x007DFC60).
        let actors = cut
            .actors
            .iter()
            .map(|a| Acted {
                state: step::ActorState {
                    pose: paragon_core::conversation::cutscene::follower_ani_hack::PoseTimer::constructed(
                        a.pose,
                        a.previous_pose,
                        a.transition_delay,
                        a.pose_speed,
                    ),
                    ..Default::default()
                },
                ..Default::default()
            })
            .collect();
        // The player's list order (0x007E3DD8, 0x007E3F45): the henchmen, then the actors with a crust parent (field
        // 5640, read into +0x508 at 0x007E03C3; not -1), moved to its end.
        let tags: Vec<String> = cut.actors.iter().map(|a| a.mapping_tag.clone()).collect();
        let crusts: Vec<bool> = cut.actors.iter().map(|a| a.crust_target.is_some()).collect();
        let bind_order = paragon_core::conversation::cutscene::actor_list::bind_order(&tags, &crusts);
        let ids: Vec<i32> = cut.actors.iter().map(|a| a.id.cast_signed()).collect();
        let camera_targets: Vec<Option<i32>> = cut.actors.iter().map(|a| a.camera_target.map(|t| t as i32)).collect();
        let links: Vec<Vec<i32>> = cut
            .actors
            .iter()
            .map(|a| {
                a.actions
                    .iter()
                    .filter_map(|x| match &x.kind {
                        Kind::LinkToActor(link) => Some(link.target.cast_signed()),
                        _ => None,
                    })
                    .collect()
            })
            .collect();
        let deps = paragon_core::conversation::cutscene::actor_list::actor_dependencies(&ids, &camera_targets, &links);
        let master: Vec<bool> = cut.actors.iter().map(|a| a.master).collect();
        let step_order = paragon_core::conversation::cutscene::actor_list::step_order(&bind_order, &deps, &master);
        Self {
            fog_action: None,
            plain: None,
            name,
            player,
            cut,
            bind_order,
            step_order,
            stage_file: None,
            line,
            continued: false,
            actors,
            links: Default::default(),
            froze: Vec::new(),
            henchman: None,
            henchmen: Default::default(),
            paired: Vec::new(),
            camera: None,
            frame_effects: Vec::new(),
            incoming: Vec3::ZERO,
            offset: Vec3::ZERO,
            stepped: f32::NEG_INFINITY,
            camera_id: None,
            started: Default::default(),
            movie_requests: Vec::new(),
            movie_stops: Vec::new(),
            engine_sounds: Vec::new(),
            line_starts: Vec::new(),
            no_voice: false,
            voiced: None,
            voice_heard: false,
            sound_requests: Vec::new(),
            face_requests: Vec::new(),
            auto_lift: None,
            step_buffers: Default::default(),
        }
    }

    /// The objects it has bound (the player's records +0xF0).
    pub fn bound_objects(&self) -> Vec<u32> {
        self.actors.iter().filter_map(|a| a.object).collect()
    }

    /// The player's LOD position as of the time shown (SampleLodPosition 0x007D2CF0, core's
    /// `player::sample_lod_position`; +0x570 has it a second on, for the streaming Paragon doesn't do): the file's
    /// three curves and its origin, the stage's place where it hasn't three.
    pub fn lod_position(&self) -> Vec3 {
        let t = self.player.time();
        let [x, y, z] = self.cut.lod_curves.as_slice() else {
            return self.stage().0;
        };
        let curves = [value_at(x, t), value_at(y, t), value_at(z, t)];
        let origin = paragon_core::math::Vec3::from_array(self.cut.lod_origin_position);
        // A file with no orientation is read as the identity (the exe's default); one of zeros is taken as it
        // ([`quat`]).
        let turn = quat(self.cut.lod_origin_orientation);
        rules::player::sample_lod_position(self.player.stage(), (origin, turn.core()), &curves).glam()
    }
    pub fn is_line_cut(&self) -> bool {
        self.line.is_some()
    }

    /// A line's cut that does not wait on its voice (CutscenePlayUntilVoCompletes 0, the player's +0x11C).
    pub fn runs_on_past_voice(&self) -> bool {
        self.is_line_cut() && !self.cut.play_until_vo_completes
    }
    /// A line cut's length for the line's timer (ShowLine 0x0068E250, 0x0068E5BE-0x0068E5FF): its run time, or 1.0
    /// where it waits on its voice (PlayUntilVo) and the line is NoVOIngame (core's `staging::cut_line_length`).
    pub(in super::super) fn line_length(&self) -> f32 {
        paragon_core::game_modes::staging::cut_line_length(
            self.cut.run_time,
            self.cut.play_until_vo_completes,
            self.no_voice,
        )
    }

    /// Part of `CutscenePlayer::IsFinished` (0x007CD290): ended, and for a cut that plays until its voice completes
    /// (+0x11C), with no line still speaking (+0xE8).
    pub(in super::super) fn finished(&self, speaking: bool) -> bool {
        self.player.is_finished(speaking)
    }

    /// Part of the player's update by a frame's seconds (`CutscenePlayer::Update` 0x007E3D30, core's
    /// `CutscenePlayer::update`) and, where its clock moved, the step through the actors at the time shown: a jump to a
    /// skip marker first cuts short what sounds (every actor's `StopActions`, 0x007E4354 and 0x007E4365), then the step
    /// with its `playAll`, then the sounding actions its times started ([`Playing::start_actions`]).
    pub(in super::super) fn update(&mut self, dt: f32, world: &mut paragon_core::world::World) -> PlayerUpdate {
        let update = self.player.update(dt, world);
        if let PlayerUpdate::Step { step, .. } = &update {
            if step.jumped {
                self.stop_actions(world);
            }
            let t = self.player.time();
            // `CutscenePlayer::CollectStepTimes` (0x007DA0F0, 0x007DA145..0x007DA154): the step's window starts at
            // `t - step.dt`, rounded to a float.
            let before = t - step.dt;
            // The world's streams lent to the step: a shake made in it draws the CRT stream (`CutsceneShake_MakeNoise`
            // 0x00A3C530), where the frame's other callers of `rand` find it.
            let random = std::cell::Cell::new(*world.random());
            let grid = crate::movement::walk::shown_grid_in(world.ecs());
            let ground = world.ecs().get_resource::<crate::movement::ground::Ground>();
            let times = self.step_to(t, before, step.play_all, &random, grid, ground);
            *world.random_mut() = random.get();
            self.start_actions_at(step.play_all, &times, before);
        }
        update
    }

    /// Voice slots owned by this cut's speaking actors (`ActionSpeakLine::Stop` `0x007CE660`, `~ActionSpeakLine`
    /// `0x007D9760`), falling back to actor 0 when a cut has no `SPEAK_LINE` action.
    pub(in super::super) fn speak_line_slots(&self) -> Vec<crate::audio::VoiceSlot> {
        let is_line_cut = self.is_line_cut();
        let mut slots: Vec<_> = self
            .cut
            .actors
            .iter()
            .enumerate()
            .filter(|(_, actor)| {
                crate::conversation::cutscene::has_action(actor, crate::conversation::cutscene::SPEAK_LINE)
            })
            .map(|(i, _)| crate::audio::VoiceSlot::cutscene_actor(is_line_cut, i))
            .collect();
        if slots.is_empty() {
            slots.push(crate::audio::VoiceSlot::cutscene_actor(is_line_cut, 0));
        }
        slots
    }

    /// Part of `CutscenePlayer::Update` (0x007E3D30): a jump runs every actor's `Actor::StopActions` (0x007D0B20, at
    /// 0x007E4354 and 0x007E4365) and clears the speaking count (+0xE8, 0x007E4377): each movie action's and sound
    /// action's `Stop` (0x007CE880, 0x007CD2D0), each speaking or face-animated actor's voice and face snapped to rest
    /// (`ActionSpeakLine::Stop` `0x007CE660`, `ActionAnimateFace::Stop` `0x007CE960`: `StopAnimation(true, true)`,
    /// ending a line cut's voice wait) and every sound the cut started.
    fn stop_actions(&mut self, world: &mut paragon_core::world::World) {
        self.stop_movies();
        self.stop_sounds();
        for (a, actor) in self.cut.actors.iter().enumerate() {
            for (n, x) in actor.actions.iter().enumerate() {
                if matches!(
                    x.kind.number(),
                    crate::conversation::cutscene::SPEAK_LINE | crate::conversation::cutscene::ANIMATE_FACE
                ) {
                    self.started.remove(&(a, n));
                }
            }
        }
        let slots = self.speak_line_slots();
        let ecs = world.ecs_mut();
        if let Some(line) = self.line {
            let now = ecs
                .get_resource::<Time<crate::frame::Frame>>()
                .map_or(0.0, Time::elapsed_secs);
            if let Some(mut dialogue) =
                ecs.get_resource_mut::<crate::conversation::dialogue::open_conversation::Dialogue>()
            {
                dialogue.mode.cut_voice_until(line, now);
            }
        }
        for &slot in &slots {
            ecs.write_message(crate::audio::Hush(slot));
        }
        ecs.write_message(crate::conversation::cutscene::CutsceneSound::StopAll);
        for (actor, acted) in self.cut.actors.iter().zip(&self.actors) {
            if !actor.actions.iter().any(|x| {
                matches!(
                    x.kind.number(),
                    crate::conversation::cutscene::SPEAK_LINE | crate::conversation::cutscene::ANIMATE_FACE
                )
            }) {
                continue;
            }
            let entity = acted.entity.or_else(|| {
                acted
                    .object
                    .and_then(|id| crate::scripting::objects::drawing_in(ecs, id))
            });
            if let Some(entity) = entity
                && let Ok(mut e) = ecs.get_entity_mut(entity)
            {
                let stop_voice = e
                    .get::<crate::creature::face::FacePlay>()
                    .and_then(crate::creature::face::FacePlay::slot)
                    .is_none_or(|slot| !slots.contains(&slot));
                crate::creature::face::stop_animation(&mut e, true, stop_voice, false);
            }
        }
    }

    /// One update of a frame's seconds in a world of its own; true where it jumped to a skip marker (tests).
    #[cfg(test)]
    pub(in super::super) fn step(&mut self, dt: f32) -> bool {
        let mut world = paragon_core::world::World::default();
        matches!(self.update(dt, &mut world), PlayerUpdate::Step { step, .. } if step.jumped)
    }
}

#[cfg(test)]
mod tests {
    use crate::conversation::cutscene::tests_support::{acting, cut_of, play, timed};
    use paragon_formats::cutscene::Kind;

    /// Consecutive frames through `Playing::update` must pass `t - step.dt` (the previous frame's time) rather than
    /// `step.dt` into `step_to`, so actions completed in earlier frames are never replayed.
    #[test]
    fn consecutive_update_frames_do_not_replay_past_action_boundaries() {
        let draw = timed(Kind::DrawWeapon { main: true, off: false }, 1.0, 2.0);
        let mut playing = play(cut_of(10.0, vec![acting(vec![draw])]));
        // Two warm-up frames at t = 0.0.
        playing.step(0.0);
        playing.step(0.0);
        // Advance to t = 1.5: action is live and draws the main weapon.
        playing.step(1.5);
        assert_eq!(playing.actors[0].state.weapons, Some((true, false)));
        // Advance past the action's end to t = 3.0 and clear the observed state.
        playing.step(1.5);
        playing.actors[0].state.weapons = None;
        // Advance by a small dt (0.1) to t = 3.1: window is [3.0, 3.1], NOT [0.1, 3.1].
        playing.step(0.1);
        assert_eq!(
            playing.actors[0].state.weapons, None,
            "old action in [1.0, 2.0] must not replay when advancing from 3.0 to 3.1"
        );
    }

    /// Jumping to a skip marker runs `Actor::StopActions` (`0x007D0B20`): `ActionSpeakLine::Stop` (`0x007CE660`) and
    /// `ActionAnimateFace::Stop` (`0x007CE960`) both call `StopAnimation(true, true)`, stopping active `AnimateFace`
    /// playback and snapping speaking faces to rest for both mapped creatures and unmapped figures, while normal
    /// end-of-cut release (`~ActionSpeakLine` / `~ActionAnimateFace`) keeps `rest = false`.
    #[test]
    fn skip_marker_jump_stops_animate_face_and_snaps_speaking_faces_to_rest() {
        use crate::audio::{Hush, VoiceSlot};
        use crate::conversation::cutscene::tests_support::{blank_kind, blank_line};
        use crate::conversation::cutscene::{CutsceneSound, SKIP_MARKER};
        use crate::creature::face::{FacePlay, FaceRig, attach_synthetic_face, tick_face_clock};
        use paragon_formats::cutscene::{AnimateFace, SpeakLine};
        use paragon_formats::plot::LocalisedString;

        let speak = || {
            timed(
                Kind::SpeakLine(SpeakLine {
                    text: Some(LocalisedString {
                        strref: 42,
                        text: String::new(),
                    }),
                    ..blank_line()
                }),
                0.0,
                3.0,
            )
        };
        let animate = || {
            timed(
                Kind::AnimateFace(AnimateFace {
                    text: Some(LocalisedString {
                        strref: 43,
                        text: String::new(),
                    }),
                    face_level: 0,
                }),
                0.0,
                3.0,
            )
        };
        let cut = cut_of(
            10.0,
            vec![
                acting(vec![speak(), timed(blank_kind(SKIP_MARKER), 5.0, 5.0)]),
                acting(vec![speak()]),
                acting(vec![animate()]),
            ],
        );

        let mut world = paragon_core::world::World::default();
        world.ecs_mut().init_resource::<bevy::prelude::Messages<Hush>>();
        world
            .ecs_mut()
            .init_resource::<bevy::prelude::Messages<CutsceneSound>>();
        let mapped_id = world.hero();
        let mapped = world.ecs_mut().spawn_empty().id();
        let unmapped = world.ecs_mut().spawn_empty().id();
        let face_only = world.ecs_mut().spawn_empty().id();
        let mapped_fig = attach_synthetic_face(world.ecs_mut(), mapped, Some(VoiceSlot::Cutscene(0)));
        let unmapped_fig = attach_synthetic_face(world.ecs_mut(), unmapped, Some(VoiceSlot::Cutscene(1)));
        let face_only_fig = attach_synthetic_face(world.ecs_mut(), face_only, None);

        // First clock tick puts non-rest poses on all three rigs.
        tick_face_clock(world.ecs_mut());
        assert!(!world.ecs().get::<FaceRig>(mapped_fig).unwrap().is_at_rest());
        assert!(!world.ecs().get::<FaceRig>(unmapped_fig).unwrap().is_at_rest());
        assert!(!world.ecs().get::<FaceRig>(face_only_fig).unwrap().is_at_rest());

        let mut playing = play(cut);
        playing.actors[0].object = Some(mapped_id);
        playing.actors[0].entity = Some(mapped);
        playing.actors[1].object = None;
        playing.actors[1].entity = Some(unmapped);
        playing.actors[2].object = Some(mapped_id);
        playing.actors[2].entity = Some(face_only);
        playing.started.insert((0, 0));
        playing.started.insert((1, 0));
        playing.started.insert((2, 0));

        assert!(playing.player.seek_to_next_skip_marker(&mut world));
        let mut jumped = false;
        for _ in 0..3 {
            if matches!(
                playing.update(0.1, &mut world),
                super::PlayerUpdate::Step { step, .. } if step.jumped
            ) {
                jumped = true;
            }
        }
        assert!(jumped, "skip marker seek must jump");

        // All three FacePlay components and started flags are cleared.
        assert!(world.ecs().get::<FacePlay>(mapped).is_none());
        assert!(world.ecs().get::<FacePlay>(unmapped).is_none());
        assert!(world.ecs().get::<FacePlay>(face_only).is_none());
        assert!(!playing.started.contains(&(0, 0)));
        assert!(!playing.started.contains(&(1, 0)));
        assert!(!playing.started.contains(&(2, 0)));

        // Hush emitted once per speaking actor (no duplicates).
        let hushes: Vec<VoiceSlot> = world
            .ecs_mut()
            .resource_mut::<bevy::prelude::Messages<Hush>>()
            .drain()
            .map(|Hush(slot)| slot)
            .collect();
        assert_eq!(hushes, [VoiceSlot::Cutscene(0), VoiceSlot::Cutscene(1)]);

        // Same timestamp tick (dt == 0 -> fade weight 0): all three snap immediately to rest (`rest = true`).
        tick_face_clock(world.ecs_mut());
        assert!(
            world.ecs().get::<FaceRig>(mapped_fig).unwrap().is_at_rest(),
            "mapped speaking actor must snap to rest on skip-marker jump"
        );
        assert!(
            world.ecs().get::<FaceRig>(unmapped_fig).unwrap().is_at_rest(),
            "unmapped speaking figure must snap to rest on skip-marker jump"
        );
        assert!(
            world.ecs().get::<FaceRig>(face_only_fig).unwrap().is_at_rest(),
            "AnimateFace actor must stop and snap to rest on skip-marker jump"
        );

        // Contrast: normal end-of-cut release (`~ActionSpeakLine` / `~ActionAnimateFace`) leaves `rest = false`.
        let released_actor = world.ecs_mut().spawn_empty().id();
        let released_fig = attach_synthetic_face(world.ecs_mut(), released_actor, None);
        tick_face_clock(world.ecs_mut());
        assert!(!world.ecs().get::<FaceRig>(released_fig).unwrap().is_at_rest());
        let mut release_playing = play(cut_of(5.0, vec![acting(vec![animate()])]));
        release_playing.actors[0].object = Some(mapped_id);
        release_playing.actors[0].entity = Some(released_actor);
        let mut queue = bevy::ecs::world::CommandQueue::default();
        crate::conversation::cutscene::binding::release(&mut queue, release_playing, &mut world, None, None);
        queue.apply(world.ecs_mut());
        assert!(world.ecs().get::<FacePlay>(released_actor).is_none());
        tick_face_clock(world.ecs_mut());
        assert!(
            !world.ecs().get::<FaceRig>(released_fig).unwrap().is_at_rest(),
            "normal end-of-cut release must keep rest = false"
        );
    }
}
