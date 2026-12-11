//! Shared Bevy ECS resources and synchronous [`CommandGate`] implementation.

use std::sync::{Arc, Mutex};

use paragon_plugin::prelude::*;

use crate::core::machine::TurnMachine;
use crate::core::types::HoverPreview;

/// Primary Bevy resource owning the shared [`TurnMachine`] (also read synchronously by
/// [`TurnCommandGate`]).
#[derive(Resource, Clone)]
pub struct TurnBasedState {
    pub machine: Arc<Mutex<TurnMachine>>,
    pub gate_installed: bool,
}

impl Default for TurnBasedState {
    fn default() -> Self {
        Self {
            machine: Arc::new(Mutex::new(TurnMachine::default())),
            gate_installed: false,
        }
    }
}

/// UI & hover state owned exclusively by the turn-based HUD/preview systems.
#[derive(Resource, Default)]
pub struct TurnHudState {
    pub scroll_offset: usize,
    pub hovered_fighter: Option<u32>,
    pub preview: HoverPreview,
}

/// Synchronous [`CommandGate`] installed in [`ModHooks`] that delegates every command enqueue
/// decision directly to [`TurnMachine::evaluate_command`].
pub struct TurnCommandGate {
    machine: Arc<Mutex<TurnMachine>>,
}

impl TurnCommandGate {
    pub fn new(machine: Arc<Mutex<TurnMachine>>) -> Self {
        Self { machine }
    }

    fn command_context(
        world: &ParagonWorld,
        tables: &dyn paragon_core::world::game::Data,
        object: u32,
        command: &paragon_core::game::commands::CommandData,
    ) -> (Option<AbilityInfo>, bool, u32) {
        let ab_info = if command.kind == 25 {
            command
                .ints
                .first()
                .copied()
                .map(|ab| ability_info_with_data(world, tables, object, ab))
        } else {
            None
        };
        let ranged = if command.kind == 1 {
            paragon_core::game::items::equipment::has_ranged_weapon(world, tables, object)
        } else {
            false
        };
        let target = command.objects.first().copied().unwrap_or(0);
        (ab_info, ranged, target)
    }
}

impl CommandGate for TurnCommandGate {
    fn on_command(
        &self,
        world: &ParagonWorld,
        tables: &dyn paragon_core::world::game::Data,
        object: u32,
        command: &paragon_core::game::commands::CommandData,
        source: CommandSource,
    ) -> CommandDecision {
        let (ab_info, ranged, _) = Self::command_context(world, tables, object, command);
        let mut machine = self.machine.lock().unwrap();
        let check = machine.check_command(object, command.kind, source, ab_info.as_ref(), ranged);
        if check.out_of_movement {
            machine.notify_out_of_movement(object);
        }
        check.decision
    }

    fn on_command_accepted(
        &self,
        world: &ParagonWorld,
        tables: &dyn paragon_core::world::game::Data,
        object: u32,
        command: &paragon_core::game::commands::CommandData,
        source: CommandSource,
        _decision: CommandDecision,
    ) {
        let (ab_info, ranged, target) = Self::command_context(world, tables, object, command);
        let mut machine = self.machine.lock().unwrap();
        machine.commit_command(object, command.kind, source, ab_info.as_ref(), ranged, target);
    }
}
