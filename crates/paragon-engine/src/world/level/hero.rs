//! The creature walked: the hero's spawn at the start, its walker and its clips.

mod animation;
mod performer;
mod spawn;

pub use spawn::spawn_character;

use super::drawing::DrawAssets;
use super::lights::LevelLights;
use super::redraw::Redraw;
use super::{Install, LevelRoot, MaterialDefinitions};
use crate::render::material::DefaultTextures;
use crate::render::render_path::{AreaLight, AreaLook};
use crate::scripting::performer::{Performer, Stance};
use bevy::ecs::system::SystemParam;
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::ai::movement::AppearanceMovement;
use paragon_data::tables::Tables;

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

/// The available leaves of the combat movement tree in `StrafeClips::NAMES` order, apr_base's
/// `Game_CbtStrFSpeed` (the speed with a move target, `GetSpeed` 0x00A63120) and `Anim_CbtStrFSpeed` (the speed the
/// leaves were authored at, `UpdatePlayRate` 0x00A6B5D0: the rate is the speed over it).
#[derive(Clone, Copy, Debug)]
pub struct StrafeClips {
    pub nodes: [Option<AnimationNodeIndex>; 6],
    pub speed: f32,
    pub clip_speed: f32,
}

impl StrafeClips {
    const NAMES: [&'static str; 6] = ["walkf", "walkfl", "walkfr", "walkb", "walkbl", "walkbr"];

    /// `UpdateStrafeWeights` (0x00A6B9B0) addresses each leaf independently. Spiders lack both
    /// backward diagonals and wild sylvans lack both left leaves.
    pub(super) fn load<T>(
        install: &Index,
        moves: &AppearanceMovement,
        mut add: impl FnMut(&str) -> Option<T>,
    ) -> [Option<T>; 6] {
        let tree = moves.combat_move_tree_file();
        Self::NAMES.map(|name| add(&install.tree_node_clip(tree.as_deref()?, name)?))
    }

    pub(super) fn new(
        install: &Index,
        appearance: i32,
        nodes: [Option<AnimationNodeIndex>; 6],
        clip_speed: f32,
    ) -> Option<Self> {
        nodes[0]?;
        let speed = install
            .table_number("apr_base.gda", appearance, "Game_CbtStrFSpeed")
            .ok()? as f32;
        (speed > 0.0).then_some(Self {
            nodes,
            speed,
            clip_speed,
        })
    }

    pub(crate) fn forward(self) -> AnimationNodeIndex {
        self.nodes[0].expect("strafe trees require a walkf anchor")
    }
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
            for node in strafe.nodes.into_iter().flatten() {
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
    commands: Commands<'w, 's>,
    install: Res<'w, Install>,
    definitions: Res<'w, MaterialDefinitions>,
    defaults: Res<'w, DefaultTextures>,
    area: Res<'w, AreaLight>,
    look: Res<'w, AreaLook>,
    roots: Query<'w, 's, Entity, With<LevelRoot>>,
    assets: DrawAssets<'w>,
    level_lights: Option<Res<'w, LevelLights>>,
    bindposes: ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
    clips: crate::audio::creature_sound::NamedClips<'w>,
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    /// The hero's entity where it is drawn again (`redraw_hero`).
    redraw: Option<Res<'w, Redraw>>,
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
