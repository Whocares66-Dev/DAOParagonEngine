//! Shared fixtures and helpers for the movement and pathfinding contract tests.

mod grids;
mod movement;
mod patches;
mod placement;
mod requests;
mod world;

pub(crate) use crate::ai::in_way::{Blocked, Verdict};
pub(crate) use crate::ai::movement::Motion;
pub(crate) use crate::ai::movement::frame_step::Frame;
pub(crate) use crate::ai::movement::frame_step::Stepped;
pub(crate) use crate::ai::movement::movement_controller::MovementController;
pub(crate) use crate::ai::movement::path_search::Mover;
pub(crate) use crate::ai::movement::path_search::UseRing;
pub(crate) use crate::ai::movement::undrawn_step::UndrawnFrame;
pub(crate) use crate::ai::pathfinding::grid::Grid;
pub(crate) use crate::ai::pathfinding::grid::WalkGrid;
pub(crate) use crate::ai::pathfinding::map_abstraction::Entrance;
pub(crate) use crate::ai::pathfinding::map_abstraction::GridLevel;
pub(crate) use crate::ai::pathfinding::placeable_patch::WalkPatch;
pub(crate) use crate::ai::pathfinding::placement::Scene;
pub(crate) use crate::ai::pathfinding::request_path::Answer;
pub(crate) use crate::ai::pathfinding::request_path::PathSearch;
pub(crate) use crate::ai::pathfinding::request_path::Request;
pub(crate) use crate::math::Vec2;
pub(crate) use crate::math::Vec3;
pub(crate) use crate::random::Randoms;
pub(crate) use crate::scripting::commands::Functions;
pub(crate) use crate::world::World;
pub(crate) use crate::world::game::Data;
pub(crate) use crate::world::placement::SafeProbe;
pub(crate) use crate::world::placement::{Controller, Disc, Placed};
pub(crate) use crate::world::state::object::ObjectType;
pub(crate) use std::sync::Arc;

pub(crate) use grids::*;
pub(crate) use movement::*;
pub(crate) use patches::*;
pub(crate) use placement::*;
pub(crate) use requests::*;
pub(crate) use world::*;
