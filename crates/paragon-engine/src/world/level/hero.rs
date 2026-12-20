//! The creature walked: the hero's spawn at the start, its walker and its clips.

mod spawn;

pub(super) use spawn::redraw_character;
pub use spawn::spawn_character;

use super::drawing::DrawBatch;
use super::{Install, LevelRoot};
use crate::scripting::performer::{Performer, Stance};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

/// The creature walked from clicks (spawn_character's), apart from the area's creatures, who
/// walk as their commands say.
#[derive(Component)]
pub struct Player;

/// A creature walking the level: its movement controller's state (core's
/// [`MovementController`](paragon_core::ai::movement::movement_controller::MovementController): its path and where it
/// is along it, its speeds, its orientation vector, its state, the transition clip it holds) and the handles of its
/// clips in its animation graph: its walk cycle, its pause (animation 1 from its trees, looped while it stands), its
/// run cycle (#34: anim_base row 70, runf), its run's lean clips left and right (anim_base rows 66 runleanl and 65
/// runleanr, where its trees have both) and the combat movement tree's strafe leaves.
#[derive(Component, Default)]
pub struct Walker {
    pub controller: paragon_core::ai::movement::movement_controller::MovementController<AnimationNodeIndex>,
    pub walk: Option<AnimationNodeIndex>,
    pub pause: Option<AnimationNodeIndex>,
    pub run: Option<AnimationNodeIndex>,
    pub run_lean: Option<(AnimationNodeIndex, AnimationNodeIndex)>,
    pub strafe: Option<StrafeClips>,
}

impl std::ops::Deref for Walker {
    type Target = paragon_core::ai::movement::movement_controller::MovementController<AnimationNodeIndex>;

    fn deref(&self) -> &Self::Target {
        &self.controller
    }
}

impl std::ops::DerefMut for Walker {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controller
    }
}

/// The six leaves of the combat movement tree (`walkf`, `walkfl`, `walkfr`, `walkb`, `walkbl`, `walkbr`), apr_base's
/// `Game_CbtStrFSpeed` (the speed with a move target, `GetSpeed` 0x00A63120) and `Anim_CbtStrFSpeed` (the speed the
/// leaves were authored at, `UpdatePlayRate` 0x00A6B5D0: the rate is the speed over it).
#[derive(Clone, Copy, Debug)]
pub struct StrafeClips {
    pub nodes: [AnimationNodeIndex; 6],
    pub speed: f32,
    pub clip_speed: f32,
}

impl Walker {
    /// Every locomotion clip node this walker can drive (active stance walk/run/leans, combat strafe leaves, held
    /// transition clip, and alternate stance walk/run leaves from `performer`), for `StopLeafClips` (0x00A69AA0).
    pub(crate) fn locomotion_nodes(&self, performer: Option<&Performer>) -> Vec<AnimationNodeIndex> {
        let mut nodes = Vec::with_capacity(14);
        let mut push = |node: AnimationNodeIndex| {
            if !nodes.contains(&node) {
                nodes.push(node);
            }
        };
        if let Some(node) = self.walk {
            push(node);
        }
        if let Some(node) = self.run {
            push(node);
        }
        if let Some((left, right)) = self.run_lean {
            push(left);
            push(right);
        }
        if let Some(strafe) = self.strafe {
            for node in strafe.nodes {
                push(node);
            }
        }
        if let Some(held) = self.anim.held() {
            push(held.node);
        }
        if let Some(performer) = performer {
            for stance in [performer.exploring, performer.fighting].into_iter().flatten() {
                if let Some((node, _)) = stance.walk {
                    push(node);
                }
                if let Some((node, _)) = stance.run {
                    push(node);
                }
            }
        }
        nodes
    }

    /// Applies `to`'s speeds (and locomotion cycle handles when the walker carries cycles).
    pub(crate) fn apply_stance(&mut self, to: Stance) {
        if self.walk.is_some() || self.run.is_some() {
            self.walk = to.walk.map(|(node, _)| node);
            self.run = to.run.map(|(node, _)| node);
            self.pause = Some(to.pause);
        }
        self.walk_speed = to.speed;
        self.clip_speed = to.clip_speed;
        self.run_speed = to.run_speed;
        self.run_clip_speed = to.run_clip_speed;
    }

    /// A figure drawn again (`redraw_hero`): the new figure's cycles and their speeds, the walk under way kept (its
    /// path, its facing, its speed now); a transition clip of the old graph's is dropped.
    pub(super) fn refigure(&mut self, figure: Self, stance: Option<Stance>) {
        self.walk = figure.walk;
        self.pause = figure.pause;
        self.walk_speed = figure.walk_speed;
        self.clip_speed = figure.clip_speed;
        self.run = figure.run;
        self.run_speed = figure.run_speed;
        self.run_clip_speed = figure.run_clip_speed;
        self.run_lean = figure.run_lean;
        self.strafe = figure.strafe;
        // A clip of the old graph's is dropped (its root motion runs out on its own): a start to the loops, a stop or a
        // turn to the pause.
        self.anim.let_go();
        self.anim.lean_mut().reset();
        if let Some(to) = stance {
            self.walk = to.walk.map(|(node, _)| node);
            self.run = to.run.map(|(node, _)| node);
            self.pause = Some(to.pause);
            self.walk_speed = to.speed;
            self.clip_speed = to.clip_speed;
            self.run_speed = to.run_speed;
            self.run_clip_speed = to.run_clip_speed;
        }
    }
}

/// What the hero's drawing reads and makes: the install's files and the level's light, the asset stores, where it
/// stands when drawn again and what it is doing then.
#[derive(SystemParam)]
pub struct HeroDraw<'w, 's> {
    batch: DrawBatch<'w, 's>,
    install: Res<'w, Install>,
    roots: Query<'w, 's, Entity, With<LevelRoot>>,
    drawn: Query<
        'w,
        's,
        (
            &'static Transform,
            Option<&'static mut Performer>,
            Option<&'static mut Walker>,
        ),
    >,
}
