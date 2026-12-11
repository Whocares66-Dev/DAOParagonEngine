//! The pose of the effect a creature stands under (ExecuteEffect's sub-action 51, `0x007AAC10`): a knockdown's, a
//! paralysis's, its clip's ability impacts raised as it plays, and the ExecuteEffect command's begin and end.

mod clips;
mod commands;
mod objects;
mod playback;
mod sync;

pub(in crate::scripting) use clips::{ability_impacts_of, clip_event_times, clip_step_seconds, start_motion};
pub(in crate::scripting) use commands::begin_effect_command;
pub(in crate::scripting) use objects::PoseObjects;
pub(in crate::scripting) use playback::effect_poses;

use super::{Performer, play_rows::RowRules};
use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::animation::trees::{NO_TREES, TreeSet};
use paragon_core::game::effects::animation::PoseClip;
use paragon_core::world::state::object::{Object, model_state::ModelState};
use paragon_core::world::state::object_table::ObjectId;
use std::collections::{HashMap, HashSet};

type ReplayRows<'w, 's> = Query<'w, 's, Option<&'static PlayingRows>, (With<Object>, With<ModelState>)>;
type PoseAccess<'w, 's> = ParamSet<
    'w,
    's,
    (
        &'static World,
        Poses<'static, 'static>,
        (RowRules<'static, 'static>, ReplayRows<'static, 'static>),
        PoseObjects<'static, 'static>,
    ),
>;

/// The pose of the effect a creature stands under (sub-action 51 of ExecuteEffect, `0x007AAC10`: lib-agent-2, cbt-kd).
pub(in crate::scripting) struct Pose {
    /// The effect type shown (the engine's cmd.int[0]): a different top effect starts its own pose.
    kind: i32,
    /// The animation row playing now, and when a one-shot's step ends (its TransitionTo then takes over).
    row: i32,
    step_end: Option<f32>,
    /// The end clip (a knockdown's getup) under way: when it is done.
    ending: Option<f32>,
    /// The row's clip as its ability impacts are raised from it (`PoseClip`).
    clip: PoseClip,
}

#[derive(Default)]
pub(in crate::scripting) struct PoseDrawings {
    creatures: Vec<(Entity, u32)>,
    bodied: HashSet<u32>,
    unbodied: Vec<(u32, Entity, bool)>,
    impacts: Vec<Option<i32>>,
    lengths: HashMap<i32, i32>,
}

/// The bodies and clip assets used by the effect pose pass.
#[derive(SystemParam)]
pub(in crate::scripting) struct Poses<'w, 's> {
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    clip_assets: crate::audio::creature_sound::NamedClips<'w>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
            &'static mut crate::world::level::Walker,
            &'static AnimationGraphHandle,
            &'static crate::world::level::ClipRest,
            &'static crate::world::level::ClipTree,
            &'static Transform,
        ),
    >,
    ids: Query<'w, 's, &'static ObjectId>,
    rows: crate::creature::clipset::RowsMut<'w, 's>,
    bodies: Query<'w, 's, &'static crate::world::level::ClipTree, With<Performer>>,
    objects: crate::scripting::ObjectDrawings<'w, 's>,
    figures: Query<
        'w,
        's,
        (
            &'static crate::creature::figure::FigureOf,
            &'static mut crate::creature::lookat::LookAt,
        ),
    >,
}

impl Poses<'_, '_> {
    fn trees(&self, entity: Entity) -> &TreeSet {
        self.rows.of(entity).map_or(&NO_TREES, PlayingRows::trees)
    }

    // CCObject::IsAnimationLooping checks the body's trees before the table.
    fn loops(&self, data: &InstallData, entity: Entity, row: i32) -> bool {
        paragon_core::animation::body_animation_loops(data, Some(self.trees(entity)), row)
    }
}

#[cfg(test)]
mod ecs_tests;
