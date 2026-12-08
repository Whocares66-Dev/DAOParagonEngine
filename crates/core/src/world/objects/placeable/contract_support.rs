//! Shared fixtures, commands, and observations for the placeable, door, trap, plot, and journal contracts.
//!
//! [`functions`] gives a call into the game with the chosen data and scripts. [`run_command`] runs a script command
//! through the VM. [`doors`], [`call`], and [`plot_game`] use the tables and scripts for their respective fixtures.

mod doors;
mod fixtures;
mod journal;
mod placement;
mod plots;
mod scripting;
mod tables;

pub(crate) use self::{doors::*, fixtures::*, journal::*, placement::*, plots::*, scripting::*, tables::*};
pub(crate) use super::Look;
pub(crate) use crate::math::{Vec2, Vec3};
pub(crate) use crate::scripting::machine::{Op, Script};
pub(crate) use crate::scripting::value::{OBJECT_INVALID, Value};
pub(crate) use crate::world::World;
pub(crate) use crate::world::game::Data;
pub(crate) use crate::world::plots::journal::JournalEntry;
pub(crate) use crate::world::plots::plot::{PLOT_TYPES, PlotData, PlotFile, PlotFlagData};
pub(crate) use crate::world::state::object::ObjectType;
pub(crate) use std::sync::Arc;
