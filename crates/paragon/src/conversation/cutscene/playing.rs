//! The playing cutscene's tracks sampled at a time: its actors' poses, its steps' host, its times.

use crate::conversation::cutscene::stage::{StageView, camera_tag};
use crate::conversation::cutscene::{
    ANIMATION, Acted, DEFAULT_FOV, FRAME_BUFFER_EFFECT, HEADTRACKING, Headtrack, LINK_TO_ACTOR, LineKey,
    ON_MOVIE_DUCKING, PLAY_MOVIE, Playing, SKIP_MARKER, SOUND, SPEAK_LINE,
};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::prelude::*;
use daolib_sys::{Cutscene, CutsceneAction};
use paragon_core::conversation::cutscene as rules;
use paragon_core::conversation::cutscene::DEFAULT_FPS;
use paragon_core::conversation::cutscene::follower_ani_hack::AniHacks;
use paragon_core::conversation::cutscene::player::Started;
use paragon_core::conversation::cutscene::step;
use paragon_core::math::Quat as CoreQuat;

/// The map 0x00C38E10 (core's [`AniHacks::load`]) from the install's table 289 and the list tables its rows name.
pub(super) fn ani_hacks(install: &daolib_sys::Index) -> AniHacks {
    const TABLE: i32 = paragon_core::conversation::cutscene::follower_ani_hack::FOLLOWER_ANI_HACK_TABLE;
    let cell = |row: i32, column: &str| {
        install
            .worksheet_cell(TABLE, row, column)
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
    };
    let rows = install
        .worksheet_rows(TABLE)
        .unwrap_or_default()
        .into_iter()
        .map(
            |row| paragon_core::conversation::cutscene::follower_ani_hack::AniHackRow {
                tag: cell(row, "Tag"),
                allowed_list: cell(row, "AllowedList"),
                idle: cell(row, "IdleAnimation"),
            },
        );
    AniHacks::load(rows, |list| {
        let file = format!("{list}.gda");
        install
            .table_rows(&file)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|id| {
                install
                    .table_cell(&file, id, "Animation")
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
            })
            .collect()
    })
}

/// An animation's row by its AnimName, for the hack's idle: the clip of the creature's own trees (the actor's tree name
/// +0x45C is emptied, 0x007E3618; inferred that an empty one means those).
pub(super) fn idle_clip(
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    idle: &str,
) -> Option<String> {
    const ANIMATIONS: i32 = 0;
    let row = install.worksheet_rows(ANIMATIONS).ok()?.into_iter().find(|&row| {
        install
            .worksheet_cell(ANIMATIONS, row, "AnimName")
            .ok()
            .is_some_and(|c| c.text().is_some_and(|n| n.eq_ignore_ascii_case(idle)))
    })?;
    install.anim_clip(tree.appearance, tree.gender, row)
}

/// An action's curve at a time; 0 for a curve it lacks.
fn sample(action: &CutsceneAction, curve: usize, time: f32) -> f32 {
    action.curves.get(curve).map_or(0.0, |c| c.value_at(time))
}

pub(super) fn quat(q: [f32; 4]) -> Quat {
    let q = Quat::from_array(q);
    if q.length_squared() > 1e-6 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

/// The times a step advances through (`CutscenePlayer::CollectStepTimes` 0x007DA0F0, `paragon_core::conversation::cutscene::cut_player::step_times`):
/// every action's start and stop in [before, t], ascending, once each, and t where none is within 1e-4 below it. `before` is the
/// time less the step's seconds (`paragon_core::conversation::cutscene::cut_player::step_window_start`): the cut's first step is by none, so its window is its time alone.
/// Each follower pose's end is among them (`Actor::CollectStepTimes` 0x007D8B00 adds +0x4D8 + +0x4D0 at 0x007D8D0B, once per
/// action the actor has, so only an actor with one): the transition's start as the bind left it plus the transition clip's
/// length once the actor's update has taken it ([`paragon_core::conversation::cutscene::follower_ani_hack::PoseTimer`]), `acted` being the actors as played, in the cut's order.
pub(super) fn step_times(cut: &Cutscene, acted: &[Acted], seeking: bool, before: f32, t: f32) -> Vec<f32> {
    let intervals = cut.actors.iter().flat_map(|a| &a.actions).map(|x| (x.start, x.stop));
    // In the seek's state (5) each action that wants substeps adds the 1/30 s grid (0x007D8D8D); only a head tracking does
    // (`ActionHeadtracking::WantsSubsteps` 0x007CD310, the player's bytes +0x118 and +0x11E being its constructor's 0).
    let wants = seeking
        && paragon_core::conversation::cutscene::actor::wants_substeps(false, false)
        && cut
            .actors
            .iter()
            .flat_map(|a| &a.actions)
            .any(|x| x.kind_type == HEADTRACKING);
    let substeps = if wants {
        paragon_core::conversation::cutscene::actor::seek_substeps(before, t)
    } else {
        Vec::new()
    };
    let pose_ends = cut.actors.iter().zip(acted).filter_map(|(actor, acted)| {
        let end = paragon_core::conversation::cutscene::actor::follower_pose_end(
            actor.pose.is_some(),
            acted.state.pose.length,
            acted.state.pose.start,
        );
        end.filter(|_| !actor.actions.is_empty())
    });
    paragon_core::conversation::cutscene::cut_player::step_times(intervals, pose_ends, &substeps, before, t)
}

/// The cut as the step reads it (core's `cutscene::step`): each actor's origin, pose and actions with the fields their
/// updates use, made from the file's where the cut is loaded and again where its actions are changed.
fn plain_actors(cut: &Cutscene) -> Vec<step::Actor> {
    let vertices = |curve: &daolib_sys::CutsceneCurve| {
        curve
            .vertices
            .iter()
            .map(|v| paragon_core::conversation::cutscene::curve::Vertex {
                time: v.time,
                value: v.value,
                transition: v.transition,
                control1: v.control1,
                control2: v.control2,
            })
            .collect()
    };
    cut.actors
        .iter()
        .map(|actor| step::Actor {
            id: actor.id,
            origin_position: paragon_core::math::Vec3::from_array(actor.origin_position),
            origin_orientation: CoreQuat::from_array(actor.origin_orientation).normalize(),
            pose: actor.pose,
            previous_pose: actor.previous_pose,
            camera_target: actor.camera_target,
            actions: actor
                .actions
                .iter()
                .map(|x| step::Action {
                    kind_type: x.kind_type,
                    category: x.category,
                    start: x.start,
                    stop: x.stop,
                    curves: x.curves.iter().map(vertices).collect(),
                    tag: x.tag.clone(),
                    look_at: x.look_at.clone(),
                    text: x.text,
                    visible: x.visible,
                    draw_main: x.draw_main,
                    draw_off: x.draw_off,
                    actor: x.actor,
                    node: x.node,
                    realign_start: x.realign_start,
                    realign_continue: x.realign_continue,
                    shake_type: x.shake_type,
                    link_is_target_crust: x.link_is_target_crust,
                    link_use_offset: x.link_use_offset,
                    cloth_physics: x.cloth_physics,
                    gore: x.gore,
                    fog: x.fog.is_some_and(|f| f.enabled),
                    play_gad: x.play_gad,
                    blend_gad: x.blend_gad,
                    extend_gad: x.extend_gad,
                    apply_future_gads: x.apply_future_gads,
                })
                .collect(),
        })
        .collect()
}

/// The host's answers to the step (core's `cutscene::step::Host`): the file's own samplers through the shim, the stage
/// file and the physics ground.
pub(super) struct StepHost<'a> {
    name: &'a str,
    cut: &'a Cutscene,
    stage: (Vec3, Quat),
    stage_file: Option<&'a daolib_sys::Stage>,
    henchman: Option<usize>,
    heights: &'a [f32],
    /// The actors in the player's list order ([`Playing::step_order`]).
    order: &'a [usize],
    ground: Option<crate::movement::ground::Ground>,
    /// Each actor's animation actions whose clip is an overlay.
    overlays: &'a [std::collections::HashSet<usize>],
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
        let (position, orientation) = self.cut.actors[actor].actions[action].travel_at(time);
        (
            position.map(paragon_core::math::Vec3::from_array),
            orientation.map(CoreQuat::from_array),
        )
    }

    fn travel_last_keys(&self, actor: usize, action: usize) -> (Option<paragon_core::math::Vec3>, Option<CoreQuat>) {
        // The lists are flat, (time, x, y, z) and (time, x, y, z, w) a key: the last key's floats after its time.
        let x = &self.cut.actors[actor].actions[action];
        let position = x.gad_positions.rchunks_exact(4).next();
        let orientation = x.gad_orientations.rchunks_exact(5).next();
        (
            position.map(|k| paragon_core::math::Vec3::new(k[1], k[2], k[3])),
            orientation.map(|k| CoreQuat::from_xyzw(k[1], k[2], k[3], k[4])),
        )
    }

    fn shake_tables(&self, actor: usize, action: usize) -> Vec<Vec<f32>> {
        crate::conversation::shake::tables(&self.cut.actors[actor].actions[action])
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
        let tag = self.stage_file.map(|f| camera_tag(x, f, self.cut, self.henchman));
        let found = self.stage_file.zip(tag.as_deref()).and_then(|(f, t)| f.camera(t));
        let Some(camera) = found else {
            debug!("cut {}: no stage camera for {} ({:?})", self.name, x.tag, tag);
            return None;
        };
        let (s, q) = self.stage;
        let view = StageView {
            stage: self.stage,
            file: self.stage_file,
            cut: self.cut,
            order: self.order,
            heights: self.heights,
            ground: self.ground.as_ref(),
        };
        let (position, orientation) = view.place_stage_camera(
            camera,
            x.start,
            s + q * Vec3::from_array(camera.position),
            q * quat(camera.orientation),
        );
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

/// Whether an action is live at a time: within 1e-4 s of its interval.
pub(super) fn live(action: &CutsceneAction, t: f32) -> bool {
    paragon_core::conversation::cutscene::actor::live(action.start, action.stop, t)
}

impl Playing {
    /// Where an actor's sound emitter is (the game's coordinates; `Actor::SetModelPlace` 0x007CF450, core's
    /// `player::emitter_position`): the origin for no such actor.
    pub fn emitter_position(&self, actor: usize) -> Vec3 {
        let Some(acted) = self.actors.get(actor) else {
            return Vec3::ZERO;
        };
        rules::player::emitter_position(acted.position, acted.object.is_some(), acted.height).glam()
    }

    /// Whether a speak-line action of this cut has a voice to ask for.
    pub(super) fn has_voice_action(&self) -> bool {
        !self.no_voice
            && self.cut.actors.iter().flat_map(|a| &a.actions).any(|x| {
                x.kind_type == SPEAK_LINE
                    && paragon_core::conversation::cutscene::actions::action_speak_line_voice(
                        x.text,
                        &x.vo_bank,
                        x.no_vo_in_game,
                    )
            })
    }

    /// The line whose subtitle shows: the one spoken last, unless its voice is over (0x006920B0 clears the text then).
    pub(super) fn subtitle_shown(&self) -> Option<u32> {
        self.subtitle.filter(|s| self.voice_ended != Some(*s))
    }

    pub(super) fn new(name: String, mut cut: Cutscene, stage: (Vec3, Quat), line: Option<LineKey>) -> Self {
        // `CutscenePlayer::AddActor` (0x007E0D20): an actor of id -1 is dropped at once.
        cut.actors
            .retain(|a| paragon_core::conversation::cutscene::cut_player::actor_kept(a.id as i32));
        // An actor's list holds only what `CreateAction` (0x007DDAA0) makes (core's `keep_created_actions`); the henchman list
        // is taken so as it is added (core's `apply_henchman_actions`).
        for actor in &mut cut.actors {
            paragon_core::conversation::cutscene::cut_player::keep_created_actions(&mut actor.actions, |x| x.kind_type);
        }
        // Each action as `CreateAction` (0x007DDAA0) makes it: a spoken line's stop is its constructor's (0x007DC0D0).
        for x in cut
            .actors
            .iter_mut()
            .flat_map(|a| &mut a.actions)
            .chain(&mut cut.henchman_actions)
        {
            x.stop = paragon_core::conversation::cutscene::actions::action_speak_line(x.kind_type, x.stop);
        }
        // The load takes 30 for an FPS the file does not write and keeps a written 0 (0x007E1AEB, 0x007E1B1E; core's reader), which
        // the clock takes as 30 (core's FrameTime). AreaRequired is 1 unwritten (0x007E19F6); ACHT's speed 1 (0x007DA85A).
        let fps = if cut.fps == 0 {
            DEFAULT_FPS as f32
        } else {
            cut.fps as f32
        };
        let mut markers: Vec<f32> = cut
            .actors
            .iter()
            .flat_map(|a| a.actions.iter())
            .filter(|x| x.kind_type == SKIP_MARKER)
            .map(|x| x.start)
            .collect();
        markers.sort_by(f32::total_cmp);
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
        // The player's list order (0x007E3DD8, 0x007E3F45): the henchmen, then the actors with a crust parent (field 5640,
        // read into +0x508 at 0x007E03C3; not -1), moved to its end.
        let tags: Vec<String> = cut.actors.iter().map(|a| a.mapping_tag.clone()).collect();
        let crusts: Vec<bool> = cut.actors.iter().map(|a| a.crust_parent.is_some()).collect();
        let bind_order = paragon_core::conversation::cutscene::cut_player::bind_order(&tags, &crusts);
        let ids: Vec<i32> = cut.actors.iter().map(|a| a.id.cast_signed()).collect();
        let camera_targets: Vec<Option<i32>> = cut.actors.iter().map(|a| a.camera_target.map(|t| t as i32)).collect();
        let links: Vec<Vec<i32>> = cut
            .actors
            .iter()
            .map(|a| {
                a.actions
                    .iter()
                    .filter(|x| x.kind_type == LINK_TO_ACTOR)
                    .map(|x| x.actor)
                    .collect()
            })
            .collect();
        let deps = paragon_core::conversation::cutscene::cut_player::actor_dependencies(&ids, &camera_targets, &links);
        let master: Vec<bool> = cut.actors.iter().map(|a| a.master).collect();
        let step_order = paragon_core::conversation::cutscene::cut_player::step_order(&bind_order, &deps, &master);
        Self {
            fog_action: None,
            plain: None,
            name,
            clock: paragon_core::conversation::cutscene::cut_player::Clock::new(fps, cut.run_time),
            cut,
            bind_order,
            step_order,
            stage,
            stage_file: None,
            line,
            at_speaker: false,
            continued: false,
            actors,
            markers,
            froze: Vec::new(),
            henchman: None,
            henchmen: Default::default(),
            paired: Vec::new(),
            camera: None,
            render_loaded: false,
            frame_effects: Vec::new(),
            subtitle: None,
            incoming: Vec3::ZERO,
            offset: Vec3::ZERO,
            stepped: f32::NEG_INFINITY,
            camera_id: None,
            fog: None,
            started: Default::default(),
            movie_requests: Vec::new(),
            movie_stops: Vec::new(),
            engine_sounds: Vec::new(),
            voice_requests: Vec::new(),
            no_voice: false,
            stop_on_release: false,
            skipped: false,
            ending: false,
            voiced: None,
            voice_heard: false,
            voice_ended: None,
            sound_requests: Vec::new(),
            face_requests: Vec::new(),
            auto_lift: None,
        }
    }

    /// The objects it has bound (the player's records +0xF0).
    pub fn bound_objects(&self) -> Vec<u32> {
        self.actors.iter().filter_map(|a| a.object).collect()
    }

    /// The player's LOD position as of the time shown (SampleLodPosition 0x007D2CF0, core's `player::sample_lod_position`;
    /// +0x570 has it a second on, for the streaming Paragon doesn't do): the file's three curves and its origin, the stage's
    /// place where it hasn't three.
    pub fn lod_position(&self) -> Vec3 {
        let t = self.clock.t;
        let curves: Vec<f32> = self.cut.lod_curves.iter().map(|c| c.value_at(t)).collect();
        let origin = paragon_core::math::Vec3::from_array(self.cut.lod_origin_position);
        // A file with no orientation reads as zeros: the identity.
        let turn = if self.cut.lod_origin_orientation == [0.0; 4] {
            Quat::IDENTITY
        } else {
            quat(self.cut.lod_origin_orientation)
        };
        let stage = (self.stage.0.core(), self.stage.1.core());
        rules::player::sample_lod_position(stage, (origin, turn.core()), &curves).glam()
    }

    /// The movies, spoken lines, sounds and faces whose start the time shown has reached, once each (core's
    /// `player::starts`, which has the rules), asked of the host's players here: a movie by its name, ".bik" appended to one
    /// with no "." (0x007DCF20), with its ducking event; a sound by its event's path, from its beginning; a line's voice by its
    /// bank and string reference, for the actor's bound creature, whose face moves with the line (face.rs).
    ///
    /// A sound lives with its action, to the cut's end, where the destructor (0x007D91A0) lets it play out (0x005BAF30, the
    /// project pinned until it ends) unless the player's +0x1B4 byte is set (0x007D9209), the "(Continue.)" flag
    /// [`Playing::shows_continue`] reads, which stops it ([`CutsceneSound::Release`]). A script cutscene's skip to its end sets
    /// that byte (0x00691E32), so its sounds stop as it is let go. Its curves on the event's parameters ((value + 100) / 100, clamped to the range,
    /// 0x007D31E8) are not ported: the mixer sets an event's parameters only as it starts. `play_all` is the step's
    /// (`Step`'s `playAll`): clear, a seek's step or the cut's first, no sound starts (core's `player::starts`).
    pub(super) fn start_actions(&mut self, play_all: bool, before: f32) {
        let t = self.clock.t;
        let times = step_times(&self.cut, &self.actors, false, before, t);
        if self.plain.is_none() {
            self.plain = Some(plain_actors(&self.cut));
        }
        let plain = self.plain.as_deref().unwrap_or_default();
        let line = self.line.is_some();
        self.face_requests.clear();
        for start in rules::player::starts(plain, &times, before, t, line, play_all, &mut self.started) {
            match start {
                Started::Face(a, n) => self.face_requests.push((a, n)),
                Started::Movie(a, n) => {
                    let x = &self.cut.actors[a].actions[n];
                    if !x.movie.is_empty() {
                        self.movie_requests.push(crate::ui::video::Request {
                            name: paragon_core::conversation::cutscene::actions::action_play_movie(&x.movie),
                            origin: crate::ui::video::Origin::Cutscene,
                        });
                    }
                    // `ForScript_PlaySound("audio_categories/ducking/OnMovie", 0, 0, 0)` (CALL 0x007CE7F3).
                    self.engine_sounds.push(ON_MOVIE_DUCKING);
                }
                // Its own Stop at its length (slot +0xC, CALL at 0x007CE867).
                Started::MovieStopped(a, n) => {
                    paragon_core::conversation::cutscene::actions::action_play_movie_stop(
                        &mut self.movie_stops,
                        &mut self.started,
                        (a, n),
                    );
                }
                Started::Sound(a, n) => {
                    let x = &self.cut.actors[a].actions[n];
                    if !x.sound.is_empty() {
                        self.sound_requests.push((x.sound.clone(), a));
                    }
                }
                Started::Line(a, n) => {
                    let x = &self.cut.actors[a].actions[n];
                    // The line's first run hands its text to the cutscene's GUI (SetSubtitle, CALL 0x007CFA94).
                    self.subtitle = paragon_core::conversation::cutscene::actions::action_speak_line_update(x.text);
                    // Set anew, the text stands whatever was cleared before it (0x006920B0 only empties the GUI's text).
                    self.voice_ended = None;
                    // An action with CutsceneActionSpeakLineNoVOIngame (5565, read into the action at 0x007DC2A7) skips the
                    // project load, the event and the face.
                    if paragon_core::conversation::cutscene::actions::action_speak_line_voice(
                        x.text,
                        &x.vo_bank,
                        x.no_vo_in_game,
                    ) {
                        self.voice_requests
                            .push((x.vo_bank.clone(), x.text, self.actors[a].object, a));
                    }
                }
            }
        }
    }

    // Read by the remote control alone (remote.rs).
    #[cfg_attr(not(feature = "remote"), allow(dead_code))]
    pub fn run_time(&self) -> f32 {
        self.cut.run_time
    }

    pub fn is_line_cut(&self) -> bool {
        self.line.is_some()
    }

    /// A line's cut that does not wait on its voice (CutscenePlayUntilVoCompletes 0, the player's +0x11C).
    pub fn runs_on_past_voice(&self) -> bool {
        self.is_line_cut() && !self.cut.play_until_vo
    }

    /// The head tracking live at t, by the entity that draws each actor that has one (the latest begun): the action
    /// ([`Headtrack`]: its start and speed, core's reading of 5621, DAOLib #245), and the
    /// entity of the actor it looks at (none for an id of none, of its own, or of an actor not drawn: neutral).
    pub fn headtracks(&self) -> Vec<(Entity, Headtrack, Option<Entity>)> {
        let t = self.clock.t;
        self.cut
            .actors
            .iter()
            .zip(&self.actors)
            .filter_map(|(actor, acted)| {
                let entity = acted.entity?;
                let x = actor
                    .actions
                    .iter()
                    .filter(|x| x.kind_type == HEADTRACKING && live(x, t))
                    .max_by(|a, b| a.start.total_cmp(&b.start))?;
                let target = u32::try_from(x.actor)
                    .ok()
                    .filter(|&id| id != actor.id)
                    .and_then(|id| self.cut.actors.iter().position(|a| a.id == id))
                    .and_then(|i| self.actors[i].entity);
                let track = Headtrack {
                    start: x.start,
                    speed: x.look_speed,
                };
                Some((entity, track, target))
            })
            .collect()
    }

    /// Whether the crossing reset the look-at of the entity an actor binds to neutral since it was last asked (0x007D8692, 0x007D86A0).
    pub fn take_reset_to_neutral(&mut self, entity: Entity) -> bool {
        self.actors
            .iter_mut()
            .find(|a| a.entity == Some(entity))
            .is_some_and(|a| std::mem::take(&mut a.reset_to_neutral_due))
    }

    /// The look steps a head tracking of the actor the entity draws took since last asked (`LookAt::Apply` CALL 0x007D0E9A in
    /// `ActionHeadtracking::Update` 0x007D0D00, core's `ActorState::head_steps`), in order: the seconds each is applied for.
    pub fn take_head_steps(&mut self, entity: Entity) -> Vec<f32> {
        self.actors
            .iter_mut()
            .find(|a| a.entity == Some(entity))
            .map(|a| std::mem::take(&mut a.state.head_steps))
            .unwrap_or_default()
    }

    /// What `RealignOrientation` (0x007D0850) asks of the look-at of the entity that is a head-tracking actor's (an actor with a
    /// head-tracking action, live or not: `HasHeadtrackingAction` 0x007D09C0): its flags, and whether the step made the call, which
    /// the look-at's system answers with the placement, taking the call as made. None for an entity that is no such actor.
    pub fn take_realign(
        &mut self,
        entity: Entity,
    ) -> Option<(&mut paragon_core::conversation::cutscene::actor_realign::Realign, bool)> {
        let at = self.actors.iter().position(|a| a.entity == Some(entity))?;
        let kinds: Vec<u8> = self.cut.actors[at].actions.iter().map(|x| x.kind_type).collect();
        if !paragon_core::conversation::cutscene::actor_realign::has_headtracking_action(&kinds) {
            return None;
        }
        let acted = &mut self.actors[at];
        let due = std::mem::take(&mut acted.realign_due);
        Some((&mut acted.realign, due))
    }

    /// Each actor as of t, for looking at (the remote control): its name, the object it drives,
    /// where it is in the game's frame, and its facing's yaw in degrees; and the camera's actor.
    #[cfg_attr(not(feature = "remote"), allow(dead_code))]
    pub fn actor_places(
        &self,
    ) -> (
        Vec<(String, Option<u32>, Option<[f32; 3]>, Option<f32>)>,
        Option<String>,
    ) {
        let places = self
            .cut
            .actors
            .iter()
            .zip(&self.actors)
            .map(|(actor, acted)| {
                // `Vector3::ToAngle` (0x004EE570) of the actor's forward, the game's degrees.
                let yaw = acted
                    .orientation
                    .map(|q| q.rotate(paragon_core::math::Vec3::Y).to_angle());
                (
                    actor.name.clone(),
                    acted.object,
                    acted.position.map(|p| p.to_array()),
                    yaw,
                )
            })
            .collect();
        let camera = self.camera.and_then(|(eye, ..)| {
            self.actors
                .iter()
                .position(|a| a.position.glam() == Some(eye))
                .map(|i| self.cut.actors[i].name.clone())
        });
        (places, camera)
    }

    /// A line cut's length for the line's timer (ShowLine 0x0068E250, 0x0068E5BE-0x0068E5FF): its run time, or 1.0 where it
    /// waits on its voice (PlayUntilVo) and the line is NoVOIngame (core's `staging::cut_line_length`).
    pub(super) fn line_length(&self) -> f32 {
        paragon_core::game_modes::staging::cut_line_length(self.cut.run_time, self.cut.play_until_vo, self.no_voice)
    }

    /// Whether the offer shows "(Continue.)" for an empty reply (+0x1B4, which OfferReplies sets to the line's NoVOIngame and
    /// ShowResponses clears for a cut that does not wait on its voice; a script cutscene's skip to its end sets it, 0x00691E32).
    pub(super) fn shows_continue(&self) -> bool {
        self.stop_on_release || rules::player::shows_continue(self.no_voice, self.cut.play_until_vo)
    }

    /// `GameModeCutscene::HandleMessage_SkipCutsceneMessage` (0x00691D60) given to the cut's player (core's
    /// [`paragon_core::conversation::cutscene::cut_player::handle_message_skip_cutscene_message`]): seek to the next skip marker, or with none left set +0x1B4 and end.
    pub(super) fn skip_cutscene(&mut self) -> bool {
        let sought = paragon_core::conversation::cutscene::cut_player::handle_message_skip_cutscene_message(
            &mut self.clock,
            &self.markers,
            &mut self.stop_on_release,
        );
        if !sought {
            self.skip(); // CALL 0x007CD0F0 at 0x00691E3F
        }
        sought
    }

    /// `CutscenePlayer::Skip` (0x007CD0F0), its skipped byte ([`paragon_core::conversation::cutscene::cut_player::skip`]): set where the time shown has reached the run
    /// time, never cleared.
    fn skip(&mut self) {
        self.skipped |=
            paragon_core::conversation::cutscene::cut_player::skip(self.cut.run_time, self.clock.t).set_skipped;
    }

    /// `CutscenePlayer::IsFinished` (0x007CD290): ended, and for a cut that plays until its voice completes (+0x11C), with no
    /// line still speaking (+0xE8).
    pub(super) fn finished(&self, speaking: bool) -> bool {
        rules::player::is_finished(self.clock.ended, self.cut.play_until_vo, speaking)
    }

    /// The clock moved on by a frame's seconds (core's `Clock::update`: the first two updates by none; past the last frame
    /// only once ended, as a line's cut held at its end does), and the state as of the time shown found. A seek the clock
    /// ran (its target, [`Playing::seek_marker`]) answers true: every actor's `ResetActions` and the voice state (+0xE8) are
    /// the caller's to do, and the step went through with `playAll` false (0x007E43F8, [`paragon_core::conversation::cutscene::actor::skips_when_seeking`]), the
    /// actions it passed over never starting ([`Playing::start_actions`] from the time shown).
    pub(super) fn step(&mut self, dt: f32) -> bool {
        let before = self.stepped;
        let was_ended = self.clock.ended;
        let go = self.clock.update(dt);
        if go.reset {
            // The seek's `ResetActions` (0x007D0B20, CALLs at 0x007E4354 and 0x007E4365) runs before its `Step`.
            self.stop_movies();
            self.stop_sounds();
        }
        // State 3's call of Step, 0x007E4406; a seek's is the same call with `playAll` false (state 5's, 0x007E44C6, is the
        // scrub's: the player enters it only with the +0x99 bit 4 at 0x007E3D30, which none of its writers sets).
        self.step_to(self.clock.t, go.dt, go.play_all);
        // Ended, a cut not held at its end (+0x110, a line's) is skipped (0x007E440B-0x007E441C), which ends its play.
        if self.clock.ended && !was_ended && self.line.is_none() {
            self.skip();
        }
        self.start_actions(go.play_all, if go.reset { self.clock.t } else { before });
        go.reset
    }

    /// `ActionPlayMovie::Stop` (0x007CE880) on every movie action of the cut, started or not, as a seek's `ResetActions`
    /// (0x007D0B20, slot +0xC) and the teardown's `Actor::Reset` (0x007D8920, slot +0x8: `ActionPlayMovie::Reset` 0x007CE920)
    /// run it: [`paragon_core::conversation::cutscene::actions::action_play_movie_stop`] for each.
    pub(super) fn stop_movies(&mut self) {
        for (a, actor) in self.cut.actors.iter().enumerate() {
            for (n, _) in actor
                .actions
                .iter()
                .enumerate()
                .filter(|(_, x)| x.kind_type == PLAY_MOVIE)
            {
                paragon_core::conversation::cutscene::actions::action_play_movie_stop(
                    &mut self.movie_stops,
                    &mut self.started,
                    (a, n),
                );
            }
        }
    }

    /// `ActionSound::Stop` (0x007CD2D0) on every sound action of the cut, as a seek's `ResetActions` (0x007D0B20, slot +0xC)
    /// runs it: [`paragon_core::conversation::cutscene::actions::action_sound_stop`] for each; the instances themselves are stopped by the caller's
    /// [`CutsceneSound::StopAll`].
    fn stop_sounds(&mut self) {
        for (a, actor) in self.cut.actors.iter().enumerate() {
            for (n, _) in actor.actions.iter().enumerate().filter(|(_, x)| x.kind_type == SOUND) {
                paragon_core::conversation::cutscene::actions::action_sound_stop(&mut self.started, (a, n));
            }
        }
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` (0x007CF2E0): the clock's seek target becomes the next skip marker the seconds
    /// have not reached; the next update goes there (state 3, 0x007E4306); false where there is none.
    pub(super) fn seek_marker(&mut self) -> bool {
        self.clock.seek_to_next_skip_marker(&self.markers)
    }

    /// The step (`0x007DD4C0`): every action's start and stop in [the time before, t] and t itself, each time in turn, each
    /// actor advanced through it (`Actor::Advance` 0x007DA1E0); then what the whole of it shows: the camera, and the frame
    /// effects live at t. An actor's state carries from one step to the next: its place and turn are what the actions last set.
    /// At its end each actor's room is found again where it has none or the step moved it (0x007DD770, core's
    /// `step::step_update_room`); a figure of the cut's own is lit by that room (`figure_light::HeldRoom`, set in `update`).
    ///
    /// Left:
    /// - The time since the time before that `Step` hands `Advance` with each time (`*it - previous`, 0x007DD673, the
    ///   first previous being the clock's time less the step's own `dt`, 0x007DD5D2): core's `step::advance` takes none,
    ///   and what reads it is `Advance`'s (0x007DA481).
    /// - `SoundManager::FlushListenerPosition` (0x005B6440) and `SoundManager::Update(5, dt)` (0x005BD880) in cutscene mode
    ///   (0x007DD739): the host's mixer places its listener from the cut's camera and updates every frame
    ///   (audio/mixer.rs `place_listener`).
    /// - The room of an actor that drives an area's creature: its model's room is also its creature's own
    ///   (`CCObject::UpdateRoom` 0x00695D70), which the host works out from the creature's place (`Ground::room_of`); the
    ///   cut's is kept in the actor's state and not put over it.
    ///
    /// `play_all` is `Step`'s flag (0x007DD4C0's second argument, `playAll`): set for a frame's step, clear for a
    /// seek's (`seek_marker`), which leaves out the actions that skip when seeking ([`paragon_core::conversation::cutscene::actor::skips_when_seeking`]).
    /// `dt` is `Step`'s seconds (the clock's step): the window starts at `t - dt` (0x007DA0F0, [`paragon_core::conversation::cutscene::cut_player::step_window_start`]).
    fn step_to(&mut self, t: f32, dt: f32, play_all: bool) {
        self.stepped = t;
        let before = paragon_core::conversation::cutscene::cut_player::step_window_start(t, dt);
        // The step's own time is among them (0x007DA0F0's final rule).
        let times = step_times(&self.cut, &self.actors, !play_all, before, t);
        let mut player = step::PlayerState {
            camera_id: self.camera_id,
            fog: self.fog_action,
            offset: self.offset.core(),
        };
        self.with_step_ctx(!play_all, |ctx, host, actors| {
            // `Step` keeps where each actor stands before its times (+0xD0, 0x007DD59D), for the room pass at its end.
            let before: Vec<paragon_core::math::Vec3> = (0..actors.len())
                .map(|a| step::get_position(ctx, a, &actors[a].state))
                .collect();
            // `Step` clears each actor's applied-look flag before its times (0x007DD4C0, the store of +0x162 at the head of the function).
            for acted in actors.iter_mut() {
                acted.realign.step();
            }
            // Each time, the actors in the player's sorted list (`Step` 0x007DD4C0 over +0x1CC, sorted at 0x007E3F45): the later
            // one's camera, subtitle and fog stand.
            for time in times {
                for &a in host.order {
                    let positions: Vec<Option<paragon_core::math::Vec3>> = actors.iter().map(|x| x.position).collect();
                    step::advance(ctx, a, time, play_all, &positions, &mut actors[a].state, &mut player);
                }
            }
            // The room pass (0x007DD770): each actor's room found again where it has none or the step moved it.
            for &a in host.order {
                let drawn = actors[a].entity.is_some();
                let room_at =
                    |at: paragon_core::math::Vec3| host.ground.as_ref().and_then(|g| g.room_at(at.to_array()));
                step::step_update_room(ctx, a, before[a], drawn, room_at, &mut actors[a].state);
            }
        });
        self.camera_id = player.camera_id;
        self.fog_action = player.fog;
        self.fog = player.fog.and_then(|(a, n)| self.cut.actors[a].actions[n].fog);
        self.offset = player.offset.glam();
        self.derive(t);
    }

    /// `f` over the cut as core's step reads it (`step::Ctx`, over the app's [`StepHost`]: the stage, its file, the ground,
    /// the actors' heights and clips) and the actors' state, which it may change: the step's (`seeking` is its `playAll`
    /// clear) and the bind's.
    pub(super) fn with_step_ctx<R>(
        &mut self,
        seeking: bool,
        f: impl FnOnce(&step::Ctx, &StepHost, &mut [Acted]) -> R,
    ) -> R {
        let heights: Vec<f32> = self
            .actors
            .iter()
            .map(|a| paragon_core::conversation::cutscene::actor::get_height(a.height))
            .collect();
        if self.plain.is_none() {
            self.plain = Some(plain_actors(&self.cut));
        }
        let plain = self.plain.as_deref().unwrap_or_default();
        let overlays: Vec<std::collections::HashSet<usize>> = self
            .actors
            .iter()
            .map(|a| a.clips.iter().filter(|(_, c)| c.overlay()).map(|(n, _)| *n).collect())
            .collect();
        let has_look_at: Vec<bool> = self.actors.iter().map(|a| a.entity.is_some()).collect();
        let mapped: Vec<bool> = self.actors.iter().map(|a| a.object.is_some() && !a.figure).collect();
        // The transition clip's length where it is named and the actor's model has its graph (`UpdateFollowerAniHack`
        // 0x007D6140 asks the model's tree, +0x470): 0 where the cut's tree has no such clip.
        let transition_clip: Vec<Option<f32>> = self
            .actors
            .iter()
            .map(|a| (a.state.pose.transition && a.on_graph).then(|| a.transition.map_or(0.0, |c| c.length)))
            .collect();
        let bound_at: Vec<Option<(paragon_core::math::Vec3, CoreQuat)>> = self
            .actors
            .iter()
            .map(|a| a.bound_at.map(|b| (b.translation.core(), b.rotation.core())))
            .collect();
        let host = StepHost {
            name: &self.name,
            cut: &self.cut,
            stage: self.stage,
            stage_file: self.stage_file.as_ref(),
            henchman: self.henchman,
            heights: &heights,
            order: &self.step_order,
            ground: crate::movement::ground::current(),
            overlays: &overlays,
        };
        let grid = crate::movement::walk::current();
        let ctx = step::Ctx {
            actors: plain,
            stage: (self.stage.0.core(), self.stage.1.core()),
            henchman: self.henchman,
            auto_lift: self.auto_lift.unwrap_or(0.0),
            conversation: self.line.is_some(),
            incoming: self.incoming.core(),
            seeking,
            fps: self.clock.fps,
            grid: grid.as_deref(),
            light_occlusion: self.cut.light_occlusion,
            has_look_at: &has_look_at,
            mapped: &mapped,
            transition_clip: &transition_clip,
            bound_at: &bound_at,
            host: &host,
        };
        f(&ctx, &host, &mut self.actors)
    }

    /// What the actors' state shows at t: the frame effects live (each its own instance, 0x007D4500) and the camera.
    fn derive(&mut self, t: f32) {
        let camera_id = self.camera_id;
        let mut frame_effects: Vec<paragon_core::rendering::frame_effects::lists::CutEffect> = Vec::new();
        for (actor_at, actor) in self.cut.actors.iter().enumerate() {
            for (action_at, x) in actor.actions.iter().enumerate() {
                // A frame buffer effect (AFBE) runs from its start to before its stop: the step updates each action
                // at its exact stop, where tLocal = stop - start removes it (0x007D47AF-0x007D47E0, 0x007D8B00).
                // Every live action has its own instance (0x007D4525), its values set by core's `set_cut_effects`
                // from the parameters, the curves at the cut's time and the action's own time. Enabled while its actor
                // is the cut's master or the active camera (actor +0x24, player +0x1D8; 0x007D4536).
                // The effect is in force only while the action is live, so there is no registration to take back as
                // ActionFrameBufferEffect::Reset (0x007D4800) does from the exe's effect list.
                if x.kind_type != FRAME_BUFFER_EFFECT || !rules::player::frame_effect_live(x.start, x.stop, t) {
                    continue;
                }
                frame_effects.push(paragon_core::rendering::frame_effects::lists::CutEffect {
                    actor: actor_at,
                    action: action_at,
                    effect: x.effect.clone(),
                    enabled: actor.master || camera_id == Some(actor.id),
                    time: t - x.start,
                    parameters: x
                        .parameters
                        .iter()
                        .map(|p| paragon_core::rendering::frame_effects::lists::CutParameter {
                            name: p.name.clone(),
                            value: p.value,
                            curve: p.curve,
                            element: p.vector,
                        })
                        .collect(),
                    curves: (0..x.curves.len()).map(|c| sample(x, c, t)).collect(),
                });
            }
        }
        self.frame_effects = frame_effects;
        self.camera = camera_id.and_then(|id| {
            let at = self.cut.actors.iter().position(|a| a.id == id)?;
            let acted = &self.actors[at];
            let eye = acted.position.glam()?;
            // Already turned toward its camera target by the crossing of category 50 (core's `step::cross_fifty`).
            let turn = acted.orientation.glam().unwrap_or(self.stage.1);
            Some((eye, turn, acted.fov.unwrap_or(DEFAULT_FOV)))
        });
    }

    /// A step to `t` as a normal frame makes it (tests).
    #[cfg(test)]
    pub(super) fn run_to(&mut self, t: f32) {
        self.step_to(t, t - self.stepped, true);
    }

    /// The state as of the time shown, stepped to it (tests).
    #[cfg(test)]
    pub(super) fn pose_all(&mut self) {
        let t = self.clock.t;
        self.step_to(t, t - self.stepped, true);
    }

    /// An actor's animations live at t, each its action, weight and clip time.
    pub(super) fn weights(&self, actor: usize) -> Vec<(usize, f32, f32)> {
        let t = self.clock.t;
        let mut out = Vec::new();
        for (i, x) in self.cut.actors[actor].actions.iter().enumerate() {
            if x.kind_type != ANIMATION {
                continue;
            }
            let link = (x.link_to_movement, x.link_distances.as_slice());
            let weighed =
                rules::player::animation_weight(x.start, x.stop, x.speed, x.start_offset, link, sample(x, 0, t), t);
            if let Some((weight, clip_time)) = weighed {
                out.push((i, weight, clip_time));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::tests_support::{
        ACTION_START, ACTION_STOP, CUT_RUN_TIME, POSE_LENGTH, POSE_START, STEP_END, vertex,
    };
    use crate::conversation::cutscene::{JUMP_TO_CAMERA, JUMP_TO_PLACE, ORIENTATION_FOLLOWS_CURVE, POSITION};
    use crate::vector::ToCore;
    use crate::vector::ToGlam;
    use daolib_sys::{CurveVertex, CutsceneActor, CutsceneCurve};
    use paragon_core::conversation::cutscene::actor::DEFAULT_HEIGHT;

    /// A curve's slope at a time: core's `slope_at` (`Curve::SlopeAt` 0x007D2760) over the file's vertices.
    fn slope_at(curve: &daolib_sys::CutsceneCurve, time: f32) -> f32 {
        let cut = Cutscene {
            actors: vec![CutsceneActor {
                actions: vec![CutsceneAction {
                    curves: vec![curve.clone()],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        paragon_core::conversation::cutscene::curve::slope_at(&plain_actors(&cut)[0].actions[0].curves[0], time)
    }

    /// An actor as the step reads it.
    fn plain(actor: &CutsceneActor) -> step::Actor {
        let cut = Cutscene {
            actors: vec![actor.clone()],
            ..Default::default()
        };
        plain_actors(&cut).remove(0)
    }

    fn core_stage(stage: (Vec3, Quat)) -> (paragon_core::math::Vec3, CoreQuat) {
        (stage.0.core(), stage.1.core())
    }

    /// Where a position track puts its actor at a time (core's `step::track_position`, 0x007D0660).
    fn position_at(actor: &CutsceneActor, track: &CutsceneAction, time: f32, stage: (Vec3, Quat)) -> Vec3 {
        let c = Vec3::new(sample(track, 0, time), sample(track, 1, time), sample(track, 2, time));
        step::track_position(&plain(actor), c.core(), core_stage(stage)).glam()
    }

    /// How an orientation track turns its actor at a time (core's `step::track_orientation`, 0x007CF6B0).
    fn orientation_at(actor: &CutsceneActor, track: &CutsceneAction, time: f32, stage: (Vec3, Quat)) -> Quat {
        let angles = Vec3::new(sample(track, 0, time), sample(track, 1, time), sample(track, 2, time));
        step::track_orientation(&plain(actor), angles.core(), core_stage(stage)).glam()
    }

    /// The turn an orientation-follows-curve action gives (core's `step::heading_turn`).
    fn heading_turn(velocity: Vec3, stage: (Vec3, Quat)) -> Quat {
        step::heading_turn(velocity.core(), core_stage(stage)).glam()
    }

    /// Fixture: a stage camera tagged "cam" at `position` turned `orientation`, its field of view 35, looking at nothing.
    fn stage_cam(position: [f32; 3], orientation: Quat) -> daolib_sys::StageCamera {
        daolib_sys::StageCamera {
            tag: "cam".into(),
            position,
            orientation: orientation.to_array(),
            fov: 35.0,
            looking_from: String::new(),
            looking_at: String::new(),
            looking_at_second: String::new(),
            looking_at_type: 0,
        }
    }

    /// Fixture: the stage's local places "a" and "b".
    const PLACE_A: [f32; 3] = [0.0, 4.0, 0.0];
    const PLACE_B: [f32; 3] = [2.0, 4.0, 0.0];

    /// The pose `ActionJumpToCamera::PlaceStageCamera` (0x007DEAF0) gives actor 0's JumpToCamera action (tag "cam", from 0 s),
    /// through the host's public `stage_camera`. `jumps` are the other actors' JumpToPlace (tag, start); `heights` by actor.
    fn place_stage_camera_pose(
        stage: (Vec3, Quat),
        camera: daolib_sys::StageCamera,
        jumps: &[(&str, f32)],
        heights: &[f32],
    ) -> Option<step::JumpPose> {
        let action = |kind: u8, start: f32, tag: &str| CutsceneAction {
            kind_type: kind,
            start,
            stop: start + 1.0,
            tag: tag.into(),
            ..default()
        };
        let mut actors = vec![CutsceneActor {
            id: 1,
            actions: vec![action(JUMP_TO_CAMERA, 0.0, "cam")],
            ..default()
        }];
        for (n, &(tag, start)) in jumps.iter().enumerate() {
            actors.push(CutsceneActor {
                id: n as u32 + 2,
                actions: vec![action(JUMP_TO_PLACE, start, tag)],
                ..default()
            });
        }
        let cut = Cutscene { actors, ..default() };
        let place = |tag: &str, position: [f32; 3]| daolib_sys::StagePlace {
            tag: tag.into(),
            position,
            orientation: [0.0, 0.0, 0.0, 1.0],
            default_camera: String::new(),
        };
        let file = daolib_sys::Stage {
            places: vec![place("a", PLACE_A), place("b", PLACE_B)],
            cameras: vec![camera],
        };
        let order: Vec<usize> = (0..cut.actors.len()).collect();
        let host = StepHost {
            name: "t",
            cut: &cut,
            stage,
            stage_file: Some(&file),
            henchman: None,
            heights,
            order: &order,
            ground: None,
            overlays: &[],
        };
        step::Host::stage_camera(&host, 0, 0)
    }

    /// Fixture: a stage away from the origin, turned a quarter about z.
    fn turned_stage() -> (Vec3, Quat) {
        (
            Vec3::new(10.0, 2.0, 3.0),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        )
    }

    /// The camera's pose as the stage puts it, before any look-at: S.p + R(S.q) c.p, S.q c.q.
    fn stage_placed(stage: (Vec3, Quat), position: [f32; 3], orientation: Quat) -> (Vec3, Quat) {
        (stage.0 + stage.1 * Vec3::from_array(position), stage.1 * orientation)
    }

    /// 0x007DEB9F: a stage with no camera of the action's tag (`GetCameraPose` false) puts no pose.
    #[test]
    fn place_stage_camera_0x007deaf0_puts_no_pose_where_the_stage_lacks_the_camera() {
        let mut camera = stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY);
        camera.tag = "other".into();
        assert!(place_stage_camera_pose(turned_stage(), camera, &[], &[]).is_none());
    }

    /// 0x007DEBBE..0x007DEBD4: the position is the stage's plus the camera's turned by the stage's orientation.
    #[test]
    fn place_stage_camera_0x007deaf0_puts_the_camera_at_the_stage_place_plus_its_turned_position() {
        let pose = place_stage_camera_pose(turned_stage(), stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY), &[], &[])
            .expect("the stage's camera");
        // A quarter about z takes +x to +y.
        assert!(
            pose.position.glam().abs_diff_eq(Vec3::new(10.0, 3.0, 3.0), 1e-5),
            "{:?}",
            pose.position
        );
    }

    /// 0x007DEBED: the orientation is the stage's times the camera's, the stage's on the left.
    #[test]
    fn place_stage_camera_0x007deaf0_turns_the_camera_by_the_stage_on_the_left() {
        let own = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let stage = turned_stage();
        let pose = place_stage_camera_pose(stage, stage_cam([0.0; 3], own), &[], &[]).expect("the stage's camera");
        let turn = pose.orientation.glam();
        let expected = stage.1 * own;
        assert!(
            turn.abs_diff_eq(expected, 1e-5) || turn.abs_diff_eq(-expected, 1e-5),
            "{turn:?}"
        );
        let other = own * stage.1;
        assert!(
            !turn.abs_diff_eq(other, 1e-3) && !turn.abs_diff_eq(-other, 1e-3),
            "the order matters here"
        );
    }

    /// `GetCameraPose`'s fov out (+0x58): the camera's own field of view, untouched by the stage.
    #[test]
    fn place_stage_camera_0x007deaf0_keeps_the_cameras_own_field_of_view() {
        let pose = place_stage_camera_pose(turned_stage(), stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY), &[], &[])
            .expect("the stage's camera");
        assert_eq!(pose.fov, Some(35.0));
    }

    /// 0x007DEC0C..0x007DEC25: LookingAtType 2 pitches the stage-placed pose (`ApplyLookAtPitch` 0x007DE220), LookingFrom
    /// the place A, LookingAt the place B.
    #[test]
    fn place_stage_camera_0x007deaf0_pitches_the_stage_placed_pose_from_looking_from_to_looking_at() {
        let stage = turned_stage();
        let mut camera = stage_cam([0.0, -4.0, 1.5], Quat::IDENTITY);
        camera.looking_at_type = 2;
        camera.looking_from = "a".into();
        camera.looking_at = "b".into();
        // Actor 1 jumped to A (3.5 m tall), actor 2 to B (the default 1.75).
        let heights = [DEFAULT_HEIGHT, 3.5, DEFAULT_HEIGHT];
        let pose =
            place_stage_camera_pose(stage, camera, &[("a", 0.0), ("b", 0.0)], &heights).expect("the stage's camera");
        let (placed, turn) = stage_placed(stage, [0.0, -4.0, 1.5], Quat::IDENTITY);
        let world = |p: [f32; 3]| (stage.0 + stage.1 * Vec3::from_array(p)).core();
        let (position, orientation) = paragon_core::conversation::cutscene::actions::apply_look_at_pitch(
            placed.core(),
            turn.core(),
            &paragon_core::conversation::cutscene::actions::PitchPlaces {
                height_a: 3.5,
                ground_delta_a: 0.0,
                ground_delta_b: 0.0,
                height_b: DEFAULT_HEIGHT,
                place_a: world(PLACE_A),
                place_b: world(PLACE_B),
            },
        );
        assert!(
            pose.position.glam().abs_diff_eq(position.glam(), 1e-4),
            "{:?}",
            pose.position
        );
        let got = pose.orientation.glam();
        assert!(got.abs_diff_eq(orientation.glam(), 1e-4) || got.abs_diff_eq(-orientation.glam(), 1e-4));
        // The pitch did move it: A's height lifts the camera off the stage's pose.
        assert!((pose.position.glam().z - placed.z).abs() > 0.1, "{:?}", pose.position);
        assert!(!got.abs_diff_eq(turn, 1e-3) && !got.abs_diff_eq(-turn, 1e-3), "pitched");
    }

    /// `ApplyLookAtPitch` 0x007DE220 (0x007DE26C, 0x007DE274): with no actor jumped to either place, A or B, it does nothing and the
    /// pose stays the stage-placed one.
    #[test]
    fn apply_look_at_pitch_0x007de220_without_an_actor_at_either_place_leaves_the_pose() {
        let stage = turned_stage();
        let mut camera = stage_cam([0.0, -4.0, 1.5], Quat::IDENTITY);
        camera.looking_at_type = 2;
        camera.looking_from = "a".into();
        camera.looking_at = "b".into();
        let (placed, turn) = stage_placed(stage, [0.0, -4.0, 1.5], Quat::IDENTITY);
        for jumps in [&[("a", 0.0)][..], &[("b", 0.0)][..]] {
            let heights = [DEFAULT_HEIGHT, 3.5];
            let pose = place_stage_camera_pose(stage, camera.clone(), jumps, &heights).expect("the stage's camera");
            assert!(
                pose.position.glam().abs_diff_eq(placed, 1e-4),
                "{jumps:?}: {:?}",
                pose.position
            );
            let got = pose.orientation.glam();
            assert!(
                got.abs_diff_eq(turn, 1e-4) || got.abs_diff_eq(-turn, 1e-4),
                "{jumps:?}: {got:?}"
            );
        }
    }

    /// `ApplyLookAtPitch` 0x007DE220 (0x007DE2E3..0x007DE329): each place is taken in the world, the stage's position plus
    /// the stage-local place turned by the stage's orientation. Place A (0, 4, 0) of a stage at z 3 is at z 3, so a camera
    /// at z 4.5 is 1.5 over it, and an actor of twice 1.75 lifts it by 1.5 to 6; over the local z of 0 it would come to 9.
    /// The pose is the one core's rule gives for the two places put by `set_stage_place`.
    #[test]
    fn apply_look_at_pitch_0x007de220_takes_each_place_in_the_world_by_the_stages_pose() {
        let stage = turned_stage();
        let mut camera = stage_cam([0.0, -4.0, 1.5], Quat::IDENTITY);
        camera.looking_at_type = 2;
        camera.looking_from = "a".into();
        camera.looking_at = "b".into();
        let heights = [DEFAULT_HEIGHT, 3.5, DEFAULT_HEIGHT];
        let pose =
            place_stage_camera_pose(stage, camera, &[("a", 0.0), ("b", 0.0)], &heights).expect("the stage's camera");
        assert!((pose.position.z - 6.0).abs() < 1e-4, "{:?}", pose.position);
        let (placed, turn) = stage_placed(stage, [0.0, -4.0, 1.5], Quat::IDENTITY);
        let world = |p: [f32; 3]| {
            paragon_core::conversation::cutscene::actor::set_stage_place(
                Vec3::from_array(p).core(),
                stage.0.core(),
                stage.1.core(),
            )
        };
        let places = paragon_core::conversation::cutscene::actions::PitchPlaces {
            height_a: 3.5,
            ground_delta_a: 0.0,
            ground_delta_b: 0.0,
            height_b: DEFAULT_HEIGHT,
            place_a: world(PLACE_A),
            place_b: world(PLACE_B),
        };
        let (_, in_world) =
            paragon_core::conversation::cutscene::actions::apply_look_at_pitch(placed.core(), turn.core(), &places);
        let got = pose.orientation.glam();
        assert!(
            got.abs_diff_eq(in_world.glam(), 1e-4) || got.abs_diff_eq(-in_world.glam(), 1e-4),
            "{got:?}"
        );
        // With the places left in the stage's frame the turn is another.
        let local = paragon_core::conversation::cutscene::actions::PitchPlaces {
            place_a: Vec3::from_array(PLACE_A).core(),
            place_b: Vec3::from_array(PLACE_B).core(),
            ..places
        };
        let (_, in_stage) =
            paragon_core::conversation::cutscene::actions::apply_look_at_pitch(placed.core(), turn.core(), &local);
        assert!(
            !got.abs_diff_eq(in_stage.glam(), 1e-3) && !got.abs_diff_eq(-in_stage.glam(), 1e-3),
            "{got:?}"
        );
    }

    /// 0x007DEC2C..0x007DEC47: LookingAtType 1 and 3 lift the stage-placed pose by `ApplyLookAtHeight` (0x007DE060), the
    /// primary LookingAt then the secondaries; the orientation stays the stage's.
    #[test]
    fn place_stage_camera_0x007deaf0_lifts_types_1_and_3_from_the_stage_placed_pose() {
        let stage = turned_stage();
        let (placed, turn) = stage_placed(stage, [1.0, 0.0, 0.0], Quat::IDENTITY);
        // Actor 1 at A is 1 m over the 1.75 the look-at counts from, actor 2 at B 2 m over.
        let heights = [
            DEFAULT_HEIGHT,
            paragon_core::conversation::cutscene::actor::LOOK_AT_HEIGHT + 1.0,
            paragon_core::conversation::cutscene::actor::LOOK_AT_HEIGHT + 2.0,
        ];
        let pose_of = |kind: u8, second: &str| {
            let mut camera = stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY);
            camera.looking_at_type = kind;
            camera.looking_at = "a".into();
            camera.looking_at_second = second.into();
            place_stage_camera_pose(stage, camera, &[("a", 0.0), ("b", 0.0)], &heights).expect("the stage's camera")
        };
        let lifted = |kind: u8, second: &str, by: f32| {
            let pose = pose_of(kind, second);
            assert!(
                pose.position.glam().abs_diff_eq(placed + Vec3::Z * by, 1e-5),
                "type {kind} {second:?}: {:?}",
                pose.position
            );
            let got = pose.orientation.glam();
            assert!(
                got.abs_diff_eq(turn, 1e-5) || got.abs_diff_eq(-turn, 1e-5),
                "type {kind}: {got:?}"
            );
        };
        // Type 1 counts the actor's height over 1.75; averaged with the secondary's.
        lifted(1, "", 1.0);
        lifted(1, "b", 1.5);
        // Type 3 counts the ground alone, none here.
        lifted(3, "b", 0.0);
    }

    /// 0x007DEC34: any other LookingAtType leaves the stage-placed pose as it is.
    #[test]
    fn place_stage_camera_0x007deaf0_leaves_other_looking_at_types_at_the_stage_placed_pose() {
        let stage = turned_stage();
        let (placed, turn) = stage_placed(stage, [1.0, 0.0, 0.0], Quat::IDENTITY);
        let heights = [
            DEFAULT_HEIGHT,
            paragon_core::conversation::cutscene::actor::LOOK_AT_HEIGHT + 1.0,
            paragon_core::conversation::cutscene::actor::LOOK_AT_HEIGHT + 2.0,
        ];
        for kind in [0u8, 4] {
            let mut camera = stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY);
            camera.looking_at_type = kind;
            camera.looking_from = "a".into();
            camera.looking_at = "b".into();
            let pose = place_stage_camera_pose(stage, camera, &[("a", 0.0), ("b", 0.0)], &heights)
                .expect("the stage's camera");
            assert!(
                pose.position.glam().abs_diff_eq(placed, 1e-5),
                "type {kind}: {:?}",
                pose.position
            );
            let got = pose.orientation.glam();
            assert!(
                got.abs_diff_eq(turn, 1e-5) || got.abs_diff_eq(-turn, 1e-5),
                "type {kind}: {got:?}"
            );
        }
    }

    /// The look-at's actors are found at the camera action's start (`ApplyLookAtHeight`'s `FindActorJumpedToPlaceAt` with
    /// the action's +0x4): an actor whose jump begins later counts for nothing.
    #[test]
    fn place_stage_camera_0x007deaf0_looks_for_the_actors_at_the_camera_actions_start() {
        let stage = turned_stage();
        let (placed, _) = stage_placed(stage, [1.0, 0.0, 0.0], Quat::IDENTITY);
        let mut camera = stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY);
        camera.looking_at_type = 1;
        camera.looking_at = "a".into();
        let heights = [
            DEFAULT_HEIGHT,
            paragon_core::conversation::cutscene::actor::LOOK_AT_HEIGHT + 1.0,
        ];
        let pose = place_stage_camera_pose(stage, camera, &[("a", 2.0)], &heights).expect("the stage's camera");
        assert!(pose.position.glam().abs_diff_eq(placed, 1e-5), "{:?}", pose.position);
    }

    /// The field of view of the stage camera `ActionJumpToCamera::Update` (0x007DF2F0) finds for actor 0's JumpToCamera
    /// `action`, through the host's public `stage_camera`; none where none is found. The stage's cameras are "own" (fov 10),
    /// "cam_a" (20) and "cam_b" (30); its place "a" defaults to cam_a, "b" to cam_b, "bare" to none. `henchman` is actor 1's
    /// actions, the cut's henchman actor, where given; `file` false gives the cut no stage file.
    fn jump_to_camera_fov(action: CutsceneAction, henchman: Option<Vec<CutsceneAction>>, file: bool) -> Option<f32> {
        let mut actors = vec![CutsceneActor {
            id: 1,
            actions: vec![action],
            ..default()
        }];
        let henchman_at = henchman.map(|actions| {
            actors.push(CutsceneActor {
                id: 2,
                actions,
                ..default()
            });
            1
        });
        let cut = Cutscene { actors, ..default() };
        let camera = |tag: &str, fov: f32| daolib_sys::StageCamera {
            tag: tag.into(),
            fov,
            ..stage_cam([0.0; 3], Quat::IDENTITY)
        };
        let place = |tag: &str, default_camera: &str| daolib_sys::StagePlace {
            tag: tag.into(),
            position: [0.0; 3],
            orientation: [0.0, 0.0, 0.0, 1.0],
            default_camera: default_camera.into(),
        };
        let stage = daolib_sys::Stage {
            places: vec![place("a", "cam_a"), place("b", "cam_b"), place("bare", "")],
            cameras: vec![camera("own", 10.0), camera("cam_a", 20.0), camera("cam_b", 30.0)],
        };
        let order: Vec<usize> = (0..cut.actors.len()).collect();
        let host = StepHost {
            name: "t",
            cut: &cut,
            stage: (Vec3::ZERO, Quat::IDENTITY),
            stage_file: file.then_some(&stage),
            henchman: henchman_at,
            heights: &[],
            order: &order,
            ground: None,
            overlays: &[],
        };
        step::Host::stage_camera(&host, 0, 0).and_then(|pose| pose.fov)
    }

    /// A JumpToCamera tagged `tag`, with StageCameraDefault (+0x44) and the henchman flag (+0x45) as given.
    fn jump_to_camera(tag: &str, default_flag: bool, henchman_flag: bool) -> CutsceneAction {
        CutsceneAction {
            kind_type: JUMP_TO_CAMERA,
            start: 0.0,
            stop: 1.0,
            tag: tag.into(),
            stage_camera_default: default_flag,
            stage_camera_henchman: henchman_flag,
            ..default()
        }
    }

    /// A JumpToPlace to `tag`.
    fn jump_to(tag: &str) -> CutsceneAction {
        CutsceneAction {
            kind_type: JUMP_TO_PLACE,
            start: 0.0,
            stop: 1.0,
            tag: tag.into(),
            ..default()
        }
    }

    /// 0x007DF331..0x007DF359: without a stage file nothing is looked for, even a tag the stage would have.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_finds_no_camera_without_a_stage_file() {
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("own", false, false), None, true),
            Some(10.0)
        );
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("own", false, false), None, false),
            None
        );
    }

    /// `PlaceStageCamera` (0x007DEAF0) places nothing where the stage has no camera of the tag.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_finds_no_camera_the_stage_lacks() {
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("nowhere", false, false), None, true),
            None
        );
    }

    /// 0x007DF415..0x007DF419: with neither flag the camera is the action's own tag, even one that names a place.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_takes_its_own_tag_with_neither_flag() {
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("own", false, false), None, true),
            Some(10.0)
        );
        assert_eq!(jump_to_camera_fov(jump_to_camera("a", false, false), None, true), None);
    }

    /// 0x007DF430: StageCameraDefault takes the default camera of the place its tag names (`GetPlaceDefaultCamera`
    /// 0x007D1E10), "" where no place has the tag or the place names none.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_takes_the_places_default_camera_with_the_default_flag() {
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("a", true, false), None, true),
            Some(20.0)
        );
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("b", true, false), None, true),
            Some(30.0)
        );
        assert_eq!(jump_to_camera_fov(jump_to_camera("own", true, false), None, true), None);
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("bare", true, false), None, true),
            None
        );
    }

    /// 0x007DF3B1, 0x007DF3EA: the henchman flag takes the default camera of the place the henchman actor's first
    /// JumpToPlace names, not a later one's, and not the action's own tag.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_takes_the_henchmans_first_places_camera() {
        let henchman = vec![jump_to("b"), jump_to("a")];
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("own", false, true), Some(henchman), true),
            Some(30.0)
        );
    }

    /// 0x007DF3C5: a henchman actor with no JumpToPlace leaves the action's own tag.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_keeps_its_tag_when_the_henchman_has_no_place() {
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("own", false, true), Some(vec![]), true),
            Some(10.0)
        );
    }

    /// 0x007DF406: the henchman flag with no henchman actor (+0x22C null) is the empty tag, no camera; the henchman flag is
    /// read before the default flag, so it wins where both are set.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_henchman_flag_without_a_henchman_finds_nothing_and_wins_over_default() {
        assert_eq!(jump_to_camera_fov(jump_to_camera("own", false, true), None, true), None);
        assert_eq!(jump_to_camera_fov(jump_to_camera("a", true, true), None, true), None);
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("a", true, true), Some(vec![jump_to("b")]), true),
            Some(30.0)
        );
    }

    /// Fixture: an actor with no transition delay written.
    const NO_DELAY: f32 = 0.0;

    /// `Actor::CollectStepTimes` (0x007D8B00, 0x007D8D0B): a follower pose's end, the transition's start plus its length, is a
    /// step time; an actor whose start is 0 gives its length alone.
    #[test]
    fn collect_step_times_0x007d8b00_adds_the_follower_pose_end() {
        let acted = |start: f32| {
            [Acted {
                state: step::ActorState {
                    pose: paragon_core::conversation::cutscene::follower_ani_hack::PoseTimer {
                        start,
                        length: POSE_LENGTH,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            }]
        };
        let cut = Cutscene {
            run_time: CUT_RUN_TIME,
            actors: vec![CutsceneActor {
                pose: Some(1),
                actions: vec![CutsceneAction {
                    start: ACTION_START,
                    stop: ACTION_STOP,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let end = POSE_START + POSE_LENGTH;
        assert_eq!(
            step_times(&cut, &acted(POSE_START), false, f32::NEG_INFINITY, STEP_END),
            [ACTION_START, ACTION_STOP, end, STEP_END]
        );
        assert_eq!(
            step_times(&cut, &acted(NO_DELAY), false, f32::NEG_INFINITY, STEP_END),
            [ACTION_START, ACTION_STOP, POSE_LENGTH, STEP_END]
        );
    }

    /// `Actor::CollectStepTimes` (0x007D8B00): the pose end's test sits inside the loop over the actor's actions
    /// (0x007D8CED, reached once per action), so an actor with a pose and no action adds no pose end.
    #[test]
    fn collect_step_times_0x007d8b00_an_actor_with_no_action_adds_no_pose_end() {
        let acted = [Acted {
            state: step::ActorState {
                pose: paragon_core::conversation::cutscene::follower_ani_hack::PoseTimer {
                    start: POSE_START,
                    length: POSE_LENGTH,
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        }];
        let cut = Cutscene {
            run_time: CUT_RUN_TIME,
            actors: vec![CutsceneActor {
                pose: Some(1),
                transition_delay: POSE_START,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(step_times(&cut, &acted, false, f32::NEG_INFINITY, STEP_END), [STEP_END]);
    }

    /// `Curve::SlopeAt` (0x007D2760) and OrientationFollowsCurve (0x007CFD60): the heading of a track's velocity, kept
    /// after the action's stop.
    #[test]
    fn an_actor_follows_its_track_heading() {
        let mut bezier = vertex(0.0, 0.0, 0);
        bezier.control1 = [1.0, 10.0];
        bezier.control2 = [2.0, 20.0];
        let curve = |vertices: Vec<CurveVertex>| CutsceneCurve { base: 0.0, vertices };
        // Under two vertices: none. Linear: rise over span. Step and clamped ends: the first segment's, the last's.
        assert_eq!(slope_at(&curve(vec![vertex(0.0, 5.0, 1)]), 0.5), 0.0);
        let linear = curve(vec![vertex(0.0, 0.0, 1), vertex(2.0, 8.0, 2), vertex(4.0, 8.0, 1)]);
        assert!((slope_at(&linear, 1.0) - 4.0).abs() < 1e-5);
        assert_eq!(slope_at(&linear, 3.0), 0.0);
        assert!((slope_at(&linear, -5.0) - 4.0).abs() < 1e-5);
        // A Bezier on the straight line of slope 10 has it throughout.
        let line = curve(vec![bezier, vertex(3.0, 30.0, 1)]);
        assert!((slope_at(&line, 1.5) - 10.0).abs() < 1e-2);
        // A track going along +x turns its actor to -90 degrees (0 along +y, counter-clockwise), on the stage's frame.
        let stage = (Vec3::ZERO, Quat::from_rotation_z(0.5));
        let wanted = Quat::from_rotation_z(0.5 - std::f32::consts::FRAC_PI_2) * Vec3::Y;
        assert!((heading_turn(Vec3::new(1.0, 0.0, 0.0), stage) * Vec3::Y - wanted).length() < 1e-5);
        // As a step does it: the velocity the track stored at each update, the turn kept after both stop.
        let track = |stop: f32, category: u8| CutsceneAction {
            kind_type: POSITION,
            stop,
            category,
            curves: vec![
                curve(vec![vertex(0.0, 0.0, 1), vertex(10.0, 10.0, 1)]),
                curve(vec![]),
                curve(vec![]),
            ],
            ..Default::default()
        };
        let follows = |stop: f32, category: u8| CutsceneAction {
            kind_type: ORIENTATION_FOLLOWS_CURVE,
            stop,
            category,
            ..Default::default()
        };
        // The follower is listed first and has the higher category: it still runs after the track.
        let cut = Cutscene {
            run_time: 10.0,
            actors: vec![CutsceneActor {
                actions: vec![follows(4.0, 10), track(4.0, 0)],
                origin_orientation: [0.0, 0.0, 0.0, 1.0],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, stage, None);
        for t in [2.0, 9.0] {
            playing.run_to(t);
            let turned = playing.actors[0].orientation.glam().expect("turned") * Vec3::Y;
            assert!((turned - wanted).length() < 1e-5, "at {t}");
        }
    }

    /// The step's times (0x007DD4C0) and the order an actor's actions run in (0x007DA1E0): the action vector's own order, which
    /// the exe never sorts (the file lists them by category, so the track, category 0, precedes the jump, category 10), and a
    /// jump that stops after its track has stopped keeps its own pose, where a replay of every action would fall back to the
    /// track's.
    #[test]
    fn a_step_runs_the_live_actions_through_each_start_and_stop_by_category() {
        /// Fixture: the track's start.
        const TRACK_STARTS: f32 = 0.0;
        /// Fixture: the track's stop.
        const TRACK_STOPS: f32 = 2.0;
        /// Fixture: the jump's start, inside the track.
        const JUMP_STARTS: f32 = 1.0;
        /// Fixture: the jump's stop, after the track's.
        const JUMP_STOPS: f32 = 5.0;
        /// Fixture: a step's end after the track's stop and before the jump's.
        const TRACK_STOPS_AFTER: f32 = 3.0;
        let track = CutsceneAction {
            kind_type: POSITION,
            start: TRACK_STARTS,
            stop: TRACK_STOPS,
            curves: vec![
                CutsceneCurve {
                    base: 1.0,
                    vertices: Vec::new(),
                },
                CutsceneCurve::default(),
                CutsceneCurve::default(),
            ],
            ..Default::default()
        };
        let jump = CutsceneAction {
            kind_type: JUMP_TO_PLACE,
            start: JUMP_STARTS,
            stop: JUMP_STOPS,
            category: 10,
            tag: "spot".into(),
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: 10.0,
            actors: vec![CutsceneActor {
                actions: vec![track, jump],
                origin_orientation: [0.0, 0.0, 0.0, 1.0],
                final_position: [7.0, 8.0, 9.0],
                final_orientation: [0.0, 0.0, 0.0, 1.0],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            step_times(&cut, &[], false, f32::NEG_INFINITY, TRACK_STOPS_AFTER),
            [TRACK_STARTS, JUMP_STARTS, TRACK_STOPS, TRACK_STOPS_AFTER]
        );
        // A start on the step before is taken again (`prev <= start`, 0x007D8B5C).
        assert_eq!(
            step_times(&cut, &[], false, JUMP_STARTS, JUMP_STOPS),
            [JUMP_STARTS, TRACK_STOPS, JUMP_STOPS]
        );
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        // The jump's place is the stage file's (`ActionJumpToPlace::Update` 0x007DC720: without a file the constructor's
        // origin stands, 0x007DC580).
        /// Fixture: the stage place `spot`'s position.
        const SPOT: [f32; 3] = [7.0, 8.0, 9.0];
        playing.stage_file = Some(daolib_sys::Stage {
            places: vec![daolib_sys::StagePlace {
                tag: "spot".into(),
                position: SPOT,
                orientation: [0.0, 0.0, 0.0, 1.0],
                default_camera: String::new(),
            }],
            cameras: vec![],
        });
        // At 0.5 only the track is live; at 1.5 both, the jump (category 10) last; at 3.0 the track has stopped.
        playing.run_to(0.5);
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(1.0, 0.0, 0.0)));
        playing.run_to(1.5);
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(7.0, 8.0, 9.0)));
        playing.run_to(3.0);
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(7.0, 8.0, 9.0)));
    }

    #[test]
    fn a_track_places_and_turns_through_its_origin_and_the_stage() {
        let curve = |v: f32| CutsceneCurve {
            base: v,
            vertices: Vec::new(),
        };
        let actor = CutsceneActor {
            origin_position: [1.0, 0.0, 0.0],
            origin_orientation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array(),
            ..Default::default()
        };
        let track = CutsceneAction {
            curves: vec![curve(0.0), curve(2.0), curve(0.0)],
            ..Default::default()
        };
        // The origin turned a quarter about z: its +y is the world's -x.
        let p = position_at(&actor, &track, 0.0, (Vec3::ZERO, Quat::IDENTITY));
        assert!((p - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5);
        let stage = (Vec3::new(10.0, 0.0, 0.0), Quat::from_rotation_z(std::f32::consts::PI));
        let p = position_at(&actor, &track, 0.0, stage);
        assert!((p - Vec3::new(11.0, 0.0, 0.0)).length() < 1e-5);
        // Yaw 90 about z then nothing: +y looks along -x.
        let turn = CutsceneAction {
            curves: vec![curve(90.0), curve(0.0), curve(0.0)],
            ..Default::default()
        };
        let still = CutsceneActor::default();
        let q = orientation_at(&still, &turn, 0.0, (Vec3::ZERO, Quat::IDENTITY));
        assert!((q * Vec3::Y - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5);
    }

    /// `Stub::ReturnFalse` (0x005C5E80), the base `WantsSubsteps` of every action but a head tracking: a seeking step over a
    /// cut with no head tracking adds no 1/30 s grid (0x007D8D8D), where one with a head tracking (0x007CD310) does.
    #[test]
    fn return_false_0x005c5e80_an_action_but_a_head_tracking_wants_no_substeps() {
        let cut = |kind_type| Cutscene {
            actors: vec![CutsceneActor {
                id: 1,
                actions: vec![CutsceneAction {
                    kind_type,
                    start: 0.0,
                    stop: 1.0,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let acted = [Acted::default()];
        assert_eq!(step_times(&cut(ANIMATION), &acted, true, 0.1, 0.2), [0.2]);
        assert!(step_times(&cut(HEADTRACKING), &acted, true, 0.1, 0.2).len() > 1);
    }

    /// `Actor::CollectStepTimes` (0x007D8B00, `CMP [EAX + 0x94], 0x5` / `JNZ` at 0x007D8D57): the 1/30 s grid is added only
    /// while the player is seeking; a frame's step over a head tracking adds none.
    #[test]
    fn collect_step_times_0x007d8b00_adds_substeps_only_while_seeking() {
        let cut = Cutscene {
            actors: vec![CutsceneActor {
                id: 1,
                actions: vec![CutsceneAction {
                    kind_type: HEADTRACKING,
                    start: 0.0,
                    stop: 1.0,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let acted = [Acted::default()];
        assert_eq!(step_times(&cut, &acted, false, 0.1, 0.2), [0.2]);
        assert!(step_times(&cut, &acted, true, 0.1, 0.2).len() > 1);
    }
}
